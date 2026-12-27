//! Runs a level without the game and reports what happens, for level authors:
//!
//! ```text
//! cargo run --release -p pf-core --example simulate -- level.json --svg out.svg
//! ```
//!
//! The exit code is 0 when the level gets solved, 1 when it does not and 2
//! when it cannot be loaded, so that scripts can check whole campaigns.

use glam::Vec2;
use pf_core::edit;
use pf_core::part::{PartId, PartKind};
use pf_core::shape::{self, Shape};
use pf_core::sim::STEPS_PER_SECOND;
use pf_core::{
    Goal, Level, LightBeam, LinkKind, LinkView, Machine, PartView, Placed, Sim, SimEvent,
};
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::process::ExitCode;

const HELP: &str = "\
Usage: simulate LEVEL.json [options]

  --no-solution    leave out the reference solution
  --seconds N      run for at most N seconds (default 60)
  --keep-going     do not stop one second after the level is solved
  --impacts        also list collisions
  --track ID,ID    print the path of these parts, five times a second
  --svg FILE       draw outlines, trajectories and events
  --ascii          draw the same as text
  --strict         treat validation problems as errors
  --quiet          print only the result

Exit code: 0 solved, 1 not solved, 2 the level or the options are wrong.";

struct Options {
    level: String,
    solution: bool,
    seconds: f32,
    keep_going: bool,
    impacts: bool,
    track: Vec<PartId>,
    svg: Option<String>,
    ascii: bool,
    strict: bool,
    quiet: bool,
}

fn parse(mut args: impl Iterator<Item = String>) -> Result<Options, String> {
    let mut options = Options {
        level: String::new(),
        solution: true,
        seconds: 60.0,
        keep_going: false,
        impacts: false,
        track: Vec::new(),
        svg: None,
        ascii: false,
        strict: false,
        quiet: false,
    };
    while let Some(arg) = args.next() {
        let mut value = |what: &str| args.next().ok_or(format!("{arg} needs {what}"));
        match arg.as_str() {
            "--no-solution" => options.solution = false,
            "--keep-going" => options.keep_going = true,
            "--impacts" => options.impacts = true,
            "--ascii" => options.ascii = true,
            "--strict" => options.strict = true,
            "--quiet" => options.quiet = true,
            "--svg" => options.svg = Some(value("a file name")?),
            "--seconds" => {
                options.seconds = value("a number")?
                    .parse()
                    .ok()
                    .filter(|s| (0.0..=3600.0).contains(s))
                    .ok_or("--seconds needs a number up to 3600")?;
            }
            "--track" => {
                for id in value("part ids")?.split(',') {
                    let id = id.trim().parse().map_err(|_| format!("{id}: no part id"))?;
                    options.track.push(PartId(id));
                }
            }
            "--help" | "-h" => return Err(HELP.into()),
            _ if arg.starts_with('-') => return Err(format!("Unknown option {arg}\n\n{HELP}")),
            _ if options.level.is_empty() => options.level = arg,
            _ => return Err("Only one level can be given".into()),
        }
    }
    if options.level.is_empty() {
        return Err(HELP.into());
    }
    Ok(options)
}

fn main() -> ExitCode {
    let result = parse(std::env::args().skip(1)).and_then(|options| run(&options));
    match result {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::from(1),
        Err(message) => {
            eprintln!("{message}");
            ExitCode::from(2)
        }
    }
}

/// Everything recorded about a run.
struct Recording {
    /// Position of every moving part at every step, with the step at which it
    /// appeared.
    paths: BTreeMap<PartId, (PartKind, usize, Vec<Vec2>)>,
    /// Noteworthy events with their time, place and description.
    marks: Vec<(f32, Vec2, String)>,
    /// Every different beam of light that was visible.
    beams: Vec<LightBeam>,
    start: (Vec<PartView>, Vec<(usize, LinkView)>),
    end: (Vec<PartView>, Vec<(usize, LinkView)>),
}

fn run(options: &Options) -> Result<bool, String> {
    let text = std::fs::read_to_string(&options.level)
        .map_err(|error| format!("{}: {error}", options.level))?;
    let level = Level::from_json(&text).map_err(|error| format!("{}: {error}", options.level))?;
    let problems = level.validate();
    for problem in &problems {
        eprintln!("problem: {problem}");
    }
    if options.strict && !problems.is_empty() {
        return Err("The level is not valid".into());
    }
    let machine = if options.solution {
        level.solved_machine()
    } else {
        level.machine.clone()
    };
    let say = |line: String| {
        if !options.quiet {
            println!("{line}");
        }
    };
    say(format!(
        "{} - {} parts, {} links{}",
        level.title,
        machine.parts.len(),
        machine.links.len(),
        match (&level.solution, options.solution) {
            (None, _) => ", no solution in the file",
            (Some(_), true) => ", including the solution",
            (Some(_), false) => ", without the solution",
        }
    ));

    let mut sim = Sim::new(&level.room, &machine, &level.goals);
    let mut recording = Recording {
        paths: BTreeMap::new(),
        marks: Vec::new(),
        beams: Vec::new(),
        start: snapshot(&sim),
        end: Default::default(),
    };
    let mut nearest = vec![(f32::INFINITY, 0.0f32); level.goals.len()];
    let mut solved_at = None;
    let steps = (options.seconds * STEPS_PER_SECOND as f32) as usize;
    for step in 0..steps {
        for part in sim.parts() {
            if options.track.contains(&part.id) && step % (STEPS_PER_SECOND as usize / 5) == 0 {
                say(format!(
                    "{:7.2}s  {:<22} at {:6.2}, {:6.2}  turned {:5.0} deg  pose {:5.2}",
                    sim.time(),
                    name(&machine, part.id),
                    part.pos.x,
                    part.pos.y,
                    part.angle.to_degrees(),
                    part.pose
                ));
            }
            if !part.kind.def().dynamic {
                continue;
            }
            let (_, _, path) =
                recording
                    .paths
                    .entry(part.id)
                    .or_insert((part.kind, step, Vec::new()));
            path.push(part.pos);
        }
        sim.step();
        for beam in sim.light_beams() {
            if !recording.beams.contains(beam) && recording.beams.len() < 500 {
                recording.beams.push(*beam);
            }
        }
        let time = sim.time();
        for (goal, near) in level.goals.iter().zip(&mut nearest) {
            if let Some(distance) = goal_distance(&sim, goal)
                && distance < near.0
            {
                *near = (distance, time);
            }
        }
        let events: Vec<SimEvent> = sim.drain_events().collect();
        for event in events {
            if matches!(event, SimEvent::Impact { .. }) && !options.impacts {
                continue;
            }
            let (pos, text) = describe(&event, &machine, &level.goals);
            say(match pos {
                Some(pos) => format!("{time:7.2}s  {text}  at {:.2}, {:.2}", pos.x, pos.y),
                None => format!("{time:7.2}s  {text}"),
            });
            if let Some(pos) = pos
                && !matches!(event, SimEvent::Impact { .. })
            {
                recording.marks.push((time, pos, text));
            }
        }
        if sim.solved() {
            let solved = *solved_at.get_or_insert(time);
            if !options.keep_going && time > solved + 1.0 {
                break;
            }
        }
    }
    recording.end = snapshot(&sim);

    for (index, goal) in level.goals.iter().enumerate() {
        let progress = sim.goals()[index];
        let mut line = format!(
            "goal {}: [{}] {}",
            index + 1,
            if progress.met { "x" } else { " " },
            describe_goal(goal, &machine)
        );
        if let Goal::Collect { count, .. } = goal {
            let _ = write!(line, " ({} of {count} at the end)", progress.count);
        }
        if !progress.met && nearest[index].0.is_finite() {
            let (distance, time) = nearest[index];
            let _ = write!(line, " - came within {distance:.2} m at {time:.2} s");
        }
        say(line);
    }
    if let Some(file) = &options.svg {
        let svg = draw_svg(&level, &recording);
        std::fs::write(file, svg).map_err(|error| format!("{file}: {error}"))?;
        say(format!("wrote {file}"));
    }
    if options.ascii {
        print!("{}", draw_ascii(&level, &recording));
    }
    match solved_at {
        Some(time) => println!("solved after {time:.2} s"),
        None => println!("not solved within {:.1} s", sim.time()),
    }
    Ok(solved_at.is_some())
}

fn snapshot(sim: &Sim) -> (Vec<PartView>, Vec<(usize, LinkView)>) {
    (sim.parts().collect(), sim.links().collect())
}

/// How far a goal that is about places is from being met.
fn goal_distance(sim: &Sim, goal: &Goal) -> Option<f32> {
    let find = |id: PartId| sim.parts().find(|p| p.id == id);
    match goal {
        Goal::Inside { part, container } => Some(find(*part)?.pos.distance(find(*container)?.pos)),
        Goal::Reach { part, min, max } => {
            let pos = find(*part)?.pos;
            Some(pos.distance(pos.clamp(*min, *max)))
        }
        _ => None,
    }
}

fn name(machine: &Machine, id: PartId) -> String {
    match machine.part(id) {
        Some(part) => format!("{} #{}", part.kind.def().id, id.0),
        None => format!("Cannon ball #{}", id.0),
    }
}

fn describe_goal(goal: &Goal, machine: &Machine) -> String {
    let name = |id: &PartId| name(machine, *id);
    match goal {
        Goal::Inside { part, container } => format!("{} inside {}", name(part), name(container)),
        Goal::Collect {
            kind,
            count,
            container,
        } => format!("{count} x {} inside {}", kind.def().id, name(container)),
        Goal::Activate { part } => format!("activate {}", name(part)),
        Goal::Destroy { part } => format!("destroy {}", name(part)),
        Goal::Reach { part, min, max } => format!(
            "{} reaches {:.2}, {:.2} to {:.2}, {:.2}",
            name(part),
            min.x,
            min.y,
            max.x,
            max.y
        ),
    }
}

fn describe(event: &SimEvent, machine: &Machine, goals: &[Goal]) -> (Option<Vec2>, String) {
    use SimEvent::*;
    let name = |id: &PartId| name(machine, *id);
    let link = |index: usize| match machine.links.get(index) {
        Some(link) => format!(
            "{} from {} to {}",
            match link.kind {
                LinkKind::Rope => "rope",
                LinkKind::Belt => "belt",
                LinkKind::Wire => "wire",
            },
            name(&link.a.part),
            name(&link.b.part)
        ),
        None => format!("link {index}"),
    };
    let on_off = |on: bool| if on { "on" } else { "off" };
    match event {
        Impact {
            pos,
            a,
            b,
            strength,
            mass,
        } => (
            Some(*pos),
            format!("impact of {a:?} on {b:?}, {strength:.1} m/s, {mass} kg"),
        ),
        TrampolineBounce {
            part,
            pos,
            strength,
        } => (
            Some(*pos),
            format!("{} bounces something at {strength:.1} m/s", name(part)),
        ),
        BalloonPopped { part, pos } => (Some(*pos), format!("{} pops", name(part))),
        RopeCut { link: l, pos } => (Some(*pos), format!("{} is cut", link(*l))),
        RopeTaut {
            link: l,
            pos,
            strength,
        } => (
            Some(*pos),
            format!("{} pulls tight, {strength:.1} m/s", link(*l)),
        ),
        FuseLit { part, pos } => (Some(*pos), format!("fuse of {} lit", name(part))),
        Explosion { part, pos, radius } => (
            Some(*pos),
            format!("{} explodes, radius {radius} m", name(part)),
        ),
        PartShattered { part, pos } => (Some(*pos), format!("{} is destroyed", name(part))),
        CannonFired { part, pos, .. } => (Some(*pos), format!("{} fires", name(part))),
        RocketLaunched { part, pos } => (Some(*pos), format!("{} takes off", name(part))),
        SwitchToggled { part, pos, on } => (
            Some(*pos),
            format!("{} switched {}", name(part), on_off(*on)),
        ),
        ButtonChanged { part, pos, pressed } => (
            Some(*pos),
            format!(
                "{} {}",
                name(part),
                if *pressed { "pressed" } else { "released" }
            ),
        ),
        PowerChanged { part, pos, on } => {
            (Some(*pos), format!("{} goes {}", name(part), on_off(*on)))
        }
        HamsterStarted { part, pos } | MouseStarted { part, pos } => {
            (Some(*pos), format!("{} starts running", name(part)))
        }
        MagnetCaught { part, pos, caught } => (
            Some(*pos),
            format!("{} catches {}", name(part), name(caught)),
        ),
        MagnetReleased {
            part,
            pos,
            released,
        } => (
            Some(*pos),
            format!("{} lets go of {}", name(part), name(released)),
        ),
        LiftArrived { part, pos, top } => (
            Some(*pos),
            format!(
                "{} arrives at the {}",
                name(part),
                if *top { "top" } else { "bottom" }
            ),
        ),
        TimerStarted { part, pos } => (Some(*pos), format!("{} starts ticking", name(part))),
        TimerTicked { part, pos, left } => {
            (Some(*pos), format!("{} has {left} s left", name(part)))
        }
        CatMoodChanged { part, pos, mood } => (Some(*pos), format!("{} is {mood:?}", name(part))),
        BellRung {
            part,
            pos,
            strength,
        } => (
            Some(*pos),
            format!("{} rings, {strength:.1} m/s", name(part)),
        ),
        GlovePunched { part, pos } => (Some(*pos), format!("{} punches", name(part))),
        ScissorsSnapped { part, pos } => (Some(*pos), format!("{} snap shut", name(part))),
        GearsJammed { part, pos } => (Some(*pos), format!("gears jam at {}", name(part))),
        LinkRemoved { link: l, .. } => (None, format!("{} is gone", link(*l))),
        GoalMet { index } => (
            None,
            match goals.get(*index) {
                Some(goal) => format!("GOAL {} met: {}", index + 1, describe_goal(goal, machine)),
                None => format!("GOAL {} met", index + 1),
            },
        ),
        Solved => (None, "SOLVED".into()),
    }
}

/// World outline of a part in its current pose.
fn outline(part: &PartView) -> Vec<Shape> {
    let placed = Placed {
        id: part.id,
        kind: part.kind,
        pos: part.pos,
        angle: part.angle.to_degrees(),
        flip: part.flip,
        length: if part.kind.def().resize.is_some() {
            part.length
        } else {
            0.0
        },
    };
    let mut shapes: Vec<Shape> = edit::pieces(&placed)
        .into_iter()
        .filter(|p| p.role != shape::Role::Plank)
        .map(|p| match p.role {
            shape::Role::Tray => p.shape.map(false, |p| p + Vec2::new(0.0, part.pose)),
            _ => p.shape,
        })
        .collect();
    if part.kind == PartKind::Seesaw {
        let rot = Vec2::from_angle(part.angle + part.pose);
        let pivot = placed.to_world(shape::SEESAW_PIVOT);
        shapes.extend(
            shape::seesaw_plank()
                .iter()
                .map(|s| s.map(false, |p| pivot + rot.rotate(p))),
        );
    }
    shapes
}

/// Colour that stays the same for a part between runs.
fn hue(id: PartId) -> u32 {
    id.0.wrapping_mul(137) % 360
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn draw_svg(level: &Level, recording: &Recording) -> String {
    const SCALE: f32 = 60.0;
    let (width, height) = (level.room.width, level.room.height);
    let x = |p: Vec2| p.x * SCALE;
    let y = |p: Vec2| (height - p.y) * SCALE;
    let points = |list: &[Vec2]| -> String {
        list.iter()
            .map(|p| format!("{:.1},{:.1} ", x(*p), y(*p)))
            .collect()
    };
    let mut svg = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"-10 -10 {:.0} {:.0}\" \
         font-family=\"sans-serif\" font-size=\"11\">\n\
         <rect width=\"{}\" height=\"{}\" fill=\"#fbfaf7\" stroke=\"#333\" stroke-width=\"3\"/>\n",
        width * SCALE + 20.0,
        height * SCALE + 20.0,
        width * SCALE,
        height * SCALE,
    );
    svg.push_str("<g stroke=\"#e4e0d8\" stroke-width=\"1\">\n");
    for i in 1..width.ceil() as i32 {
        let x = i as f32 * SCALE;
        let _ = writeln!(svg, "<path d=\"M{x} 0V{}\"/>", height * SCALE);
    }
    for i in 1..height.ceil() as i32 {
        let y = (height - i as f32) * SCALE;
        let _ = writeln!(svg, "<path d=\"M0 {y}H{}\"/>", width * SCALE);
    }
    svg.push_str("</g>\n");

    for goal in &level.goals {
        if let Goal::Reach { min, max, .. } = goal {
            let corner = Vec2::new(min.x, max.y);
            let _ = writeln!(
                svg,
                "<rect x=\"{:.1}\" y=\"{:.1}\" width=\"{:.1}\" height=\"{:.1}\" \
                 fill=\"#3a3\" fill-opacity=\"0.2\" stroke=\"#3a3\"/>",
                x(corner),
                y(corner),
                (max.x - min.x) * SCALE,
                (max.y - min.y) * SCALE
            );
        }
    }
    // The start solid, the end as dashed outlines of what has moved.
    let mut machine = |parts: &[PartView], links: &[(usize, LinkView)], style: &str| {
        let _ = writeln!(svg, "<g {style}>");
        for part in parts {
            let fill = if part.kind.def().dynamic {
                format!("hsl({} 60% 60%)", hue(part.id))
            } else {
                "#b9b4aa".into()
            };
            for shape in outline(part) {
                let _ = match shape {
                    Shape::Circle { center, radius } => writeln!(
                        svg,
                        "<circle cx=\"{:.1}\" cy=\"{:.1}\" r=\"{:.1}\" fill=\"{fill}\"/>",
                        x(center),
                        y(center),
                        radius * SCALE
                    ),
                    Shape::Polygon(list) => {
                        writeln!(
                            svg,
                            "<polygon points=\"{}\" fill=\"{fill}\"/>",
                            points(&list)
                        )
                    }
                };
            }
        }
        for (_, link) in links {
            let color = match link.kind {
                LinkKind::Rope => "#a5712b",
                LinkKind::Belt => "#222",
                LinkKind::Wire => "#c33",
            };
            let _ = writeln!(
                svg,
                "<polyline points=\"{}\" fill=\"none\" stroke=\"{color}\" stroke-width=\"2\"/>",
                points(&link.points)
            );
        }
        svg.push_str("</g>\n");
    };
    let moved: Vec<PartView> = recording
        .end
        .0
        .iter()
        .filter(|end| {
            let start = recording.start.0.iter().find(|start| start.id == end.id);
            start.is_none_or(|start| {
                start.pos.distance(end.pos) > 0.05
                    || (start.angle - end.angle).abs() > 0.05
                    || part_tilted(start, end)
            })
        })
        .copied()
        .collect();
    machine(
        &recording.start.0,
        &recording.start.1,
        "stroke=\"#444\" stroke-width=\"1\"",
    );
    machine(
        &moved,
        &[],
        "stroke=\"#444\" stroke-width=\"1.5\" stroke-dasharray=\"5 4\" fill-opacity=\"0.25\"",
    );

    for beam in &recording.beams {
        let _ = writeln!(
            svg,
            "<polyline points=\"{}\" fill=\"none\" stroke=\"{}\" stroke-width=\"4\" \
             stroke-opacity=\"0.5\"/>",
            points(&[beam.from, beam.to]),
            if beam.focused { "#f60" } else { "#fc0" }
        );
    }

    // Trajectories, with a dot for every half second.
    let half_second = STEPS_PER_SECOND as usize / 2;
    for (id, (kind, _, path)) in &recording.paths {
        let color = format!("hsl({} 75% 38%)", hue(*id));
        let sparse: Vec<Vec2> = path
            .iter()
            .copied()
            .step_by(3)
            .chain(path.last().copied())
            .collect();
        let _ = writeln!(
            svg,
            "<polyline points=\"{}\" fill=\"none\" stroke=\"{color}\" stroke-width=\"1.6\">\
             <title>{} #{}</title></polyline>",
            points(&sparse),
            kind.def().id,
            id.0
        );
        let mut last = Vec2::INFINITY;
        for pos in path.iter().step_by(half_second) {
            if pos.distance(last) > 0.05 {
                let (x, y) = (x(*pos), y(*pos));
                let _ = writeln!(
                    svg,
                    "<circle cx=\"{x:.1}\" cy=\"{y:.1}\" r=\"2.5\" fill=\"{color}\"/>"
                );
                last = *pos;
            }
        }
    }
    for part in &recording.start.0 {
        let _ = writeln!(
            svg,
            "<text x=\"{:.1}\" y=\"{:.1}\" text-anchor=\"middle\" stroke=\"#fff\" stroke-width=\"3\" \
             paint-order=\"stroke\">{}</text>",
            x(part.pos),
            y(part.pos) + 4.0,
            part.id.0
        );
    }
    for (time, pos, text) in &recording.marks {
        let (x, y) = (x(*pos), y(*pos));
        let _ = writeln!(
            svg,
            "<g fill=\"#c1121f\"><path d=\"M{:.1} {y:.1}l5 -5l5 5l-5 5z\"/>\
             <text x=\"{:.1}\" y=\"{:.1}\" font-size=\"9\">{time:.1}s</text><title>{time:.2} s: {}</title></g>",
            x - 5.0,
            x + 7.0,
            y - 4.0,
            escape(text)
        );
    }
    svg.push_str("</svg>\n");
    svg
}

fn part_tilted(start: &PartView, end: &PartView) -> bool {
    matches!(start.kind, PartKind::Seesaw | PartKind::Lift) && (start.pose - end.pose).abs() > 0.05
}

/// Picture of the room with four characters per metre: `#` for fixed parts,
/// letters where moving parts start, dots along their paths.
fn draw_ascii(level: &Level, recording: &Recording) -> String {
    const COLUMNS: f32 = 4.0;
    const ROWS: f32 = 2.0;
    // Levels from others may contain any number here.
    let cells = |metres: f32, per: f32| (metres * per).clamp(1.0, 400.0) as usize;
    let columns = cells(level.room.width, COLUMNS);
    let rows = cells(level.room.height, ROWS);
    let mut grid = vec![vec![' '; columns]; rows];
    let cell = |p: Vec2| {
        let column = ((p.x * COLUMNS).max(0.0) as usize).min(columns - 1);
        let row = ((p.y * ROWS).max(0.0) as usize).min(rows - 1);
        (rows - 1 - row, column)
    };
    let shapes: Vec<Shape> = recording
        .start
        .0
        .iter()
        .filter(|p| !p.kind.def().dynamic)
        .flat_map(outline)
        .collect();
    for (row, line) in grid.iter_mut().enumerate() {
        for (column, cell) in line.iter_mut().enumerate() {
            let center = Vec2::new(
                (column as f32 + 0.5) / COLUMNS,
                (rows as f32 - row as f32 - 0.5) / ROWS,
            );
            if shapes.iter().any(|s| s.signed_distance(center) < 0.13) {
                *cell = '#';
            }
        }
    }
    let letters = |index: usize| char::from(b'A' + (index % 26) as u8);
    for (_, _, path) in recording.paths.values() {
        for pos in path {
            let (row, column) = cell(*pos);
            grid[row][column] = '.';
        }
    }
    let mut legend = String::new();
    for (index, (id, (kind, _, path))) in recording.paths.iter().enumerate() {
        let Some(first) = path.first() else { continue };
        let (row, column) = cell(*first);
        grid[row][column] = letters(index);
        let _ = writeln!(legend, "{} = {} #{}", letters(index), kind.def().id, id.0);
    }
    let border = format!("+{}+\n", "-".repeat(columns));
    let mut text = border.clone();
    for line in grid {
        let _ = writeln!(text, "|{}|", line.into_iter().collect::<String>());
    }
    text + &border + &legend
}
