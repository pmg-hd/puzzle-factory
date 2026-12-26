// Marks parts that need an outline: red for selected, green for hovered.

#include "mesh.hlsli"

float4 main(MeshVaryings input) : SV_Target0
{
    return input.overlay > 1.5 ? float4(1, 0, 0, 1) : float4(0, 1, 0, 1);
}
