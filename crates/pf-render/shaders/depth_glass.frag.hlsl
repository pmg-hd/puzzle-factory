// Glass lets most of the light through: only some shadow map texels are
// covered and the soft shadow filter turns them into a faint shadow.
void main(float4 pixel : SV_Position)
{
    uint2 p = uint2(pixel.xy);
    uint pattern = (p.x + p.y * 2u) % 4u;
    if (pattern != 0u)
        discard;
}
