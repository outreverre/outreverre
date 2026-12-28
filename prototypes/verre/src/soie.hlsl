// Portage de docs/reference/soie.frag.glsl. Calculé une fois par taille d'écran, puis figé.
// FOND : 0 soie, 1 blanc, 2 noir, 3 damier bruité (pire cas de lisibilité).
cbuffer Soie : register(b0) {
    float2 uZ;
    float uSeed;
    float uL;
    float4 uC[4];
    uint uFond;
    float3 _vide;
};

float4 vs(uint i : SV_VertexID) : SV_Position {
    return float4(i == 1 ? 3.0 : -1.0, i == 2 ? -3.0 : 1.0, 0.0, 1.0);
}

float hasard(float2 v) { return frac(sin(dot(v, float2(12.9898, 78.233))) * 43758.5453); }

float4 ps(float4 pos : SV_Position) : SV_Target {
    if (uFond == 1) return float4(1, 1, 1, 1);
    if (uFond == 2) return float4(0, 0, 0, 1);
    if (uFond == 3) {
        float2 k = floor(pos.xy / 24.0);
        float n = hasard(k);
        return float4(saturate(float3(n, hasard(k + 7.0), hasard(k + 19.0)) * 1.4 - 0.2), 1);
    }
    float2 p = pos.xy / uZ.y - float2(uZ.x / uZ.y, 1.0) * 0.5;
    float c = cos(-0.38), s = sin(-0.38);
    float2 q = float2(c * p.x - s * p.y, s * p.x + c * p.y);
    float3 col = lerp(uC[0].rgb, uC[1].rgb, 0.35 * smoothstep(-0.9, 0.9, q.x));
    for (int i = 0; i < 7; i++) {
        float f = float(i), x = q.x;
        float k = -0.62 + f * 0.2 + 0.17 * sin(x * 1.6 + f * 0.85 + uSeed)
                + 0.06 * sin(x * 3.7 + f * 1.9 + uSeed * 2.0) + 0.02 * sin(x * 7.1 - f + uSeed);
        float d = q.y - k;
        col *= 1.0 - (uL > 0.5 ? 0.16 : 0.6) * exp(-max(-d, 0.0) * 8.0) * step(d, 0.0);
        float a = smoothstep(0.0, 1.6 / uZ.y, d);
        d = max(d, 0.0);
        float e = 0.5 + 0.5 * sin(x * 1.5 + f * 2.3 + uSeed * 1.3);
        e *= e;
        float h = smoothstep(0.1, 0.95, sin(x * 1.2 + f * 1.45 + uSeed * 1.7));
        float3 r = lerp(uC[2].rgb, uC[3].rgb, h);
        float3 b = lerp(uC[1].rgb, uC[0].rgb, smoothstep(0.0, 0.36, d));
        b *= 1.0 + 0.1 * sin(d * 62.0 + 3.0 * sin(x * 4.0 + f)) * exp(-d * 6.0);
        b += (uL > 0.5 ? 0.35 : 1.0) * r * e * (0.62 * exp(-d * 13.0) + 0.5 * exp(-d * 110.0));
        if (uL > 0.5) b = lerp(b, r, e * 0.6 * exp(-d * 9.0));
        col = lerp(col, b, a);
    }
    col *= 1.0 - (uL > 0.5 ? 0.05 : 0.32) * dot(p, p);
    return float4(col + (hasard(pos.xy) - 0.5) / 160.0, 1.0);
}
