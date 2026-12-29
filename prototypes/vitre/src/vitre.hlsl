// Deux passes : `pose` assemble les fenêtres de derrière, `ps` les regarde à travers la vitre.
// Optique de docs/reference/verre.frag.glsl, sans dépoli.
Texture2D<float4> tS : register(t0);
SamplerState sS : register(s0);
cbuffer Zone : register(b0) {
    float4 uPose;   // rectangle posé, en pixels de la cible
    float2 uCible;  // taille de la cible
    float uDpr;
    float uMarge;   // la source dépasse la vitre d'autant, de chaque côté
};

float4 vs_pose(uint i : SV_VertexID, out float2 uv : TEXCOORD0) : SV_Position {
    uv = float2(i & 1, i >> 1);
    float2 p = (uPose.xy + uv * uPose.zw) / uCible;
    return float4(p.x * 2.0 - 1.0, 1.0 - p.y * 2.0, 0.0, 1.0);
}

float rr(float2 p, float2 t, float k) {
    float2 h = t * 0.5, q = abs(p - h) - h + k;
    return length(max(q, 0.0)) + min(max(q.x, q.y), 0.0) - k;
}
float3 tap(float2 p) {
    return tS.SampleLevel(sS, (p * uDpr + uMarge) / (uCible + 2.0 * uMarge), 0.0).rgb;
}
float3 lin(float3 c) { return pow(max(c, 0.0), 2.2); }
float ecl(float3 c) { return dot(c, float3(0.2126, 0.7152, 0.0722)); }

#ifdef POSE
float4 vs(uint i : SV_VertexID, out float2 uv : TEXCOORD0) : SV_Position { return vs_pose(i, uv); }
float4 ps(float4 pos : SV_Position, float2 uv : TEXCOORD0) : SV_Target {
    return tS.SampleLevel(sS, uv, 0.0);
}
#else
float4 vs(uint i : SV_VertexID, out float2 uv : TEXCOORD0) : SV_Position {
    uv = float2(i & 1, i >> 1);
    return float4(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, 0.0, 1.0);
}
float4 ps(float4 pos : SV_Position, float2 uv : TEXCOORD0) : SV_Target {
    float2 p = pos.xy / uDpr, T = uCible / uDpr;
    float d = rr(p, T, 26.0), a = saturate(0.5 - rr(p, T, 22.0) * uDpr);
    float2 g = float2(rr(p + float2(0.7, 0.0), T, 26.0) - rr(p - float2(0.7, 0.0), T, 26.0),
                      rr(p + float2(0.0, 0.7), T, 26.0) - rr(p - float2(0.0, 0.7), T, 26.0));
    g /= max(length(g), 1e-4);
    float b = 26.0, t = saturate(-d / b), u = 1.0 - t;
    float q = max(1.0 - u * u * u * u, 0.01), h = pow(q, 0.25), sl = min(u * u * u / pow(q, 0.75), 3.0);
    float3 n = normalize(float3(g * sl, 1.0)), I = float3(0.0, 0.0, -1.0);
    float dep = h * b + 44.0;
    float3 r1 = refract(I, n, 1.0 / 1.48), r2 = refract(I, n, 1.0 / 1.5), r3 = refract(I, n, 1.0 / 1.525);
    float3 c = float3(tap(p + r1.xy / -r1.z * dep).r, tap(p + r2.xy / -r2.z * dep).g, tap(p + r3.xy / -r3.z * dep).b);

    // L'ambiance suit la clarté moyenne, lue au dernier niveau réduit : rien ne revient au processeur.
    float moyenne = ecl(lin(tS.SampleLevel(sS, float2(0.5, 0.5), 16.0).rgb));
    bool clair = moyenne > 0.22;
    float3 l = lin(c);
    float3 teinte = clair ? float3(0.94, 0.92, 0.93) : float3(0.008, 0.012, 0.05);
    l = lerp(l, teinte, 0.06);
    // Teinte locale : seulement là où le texte l'exige, comme dans outreverre-hote::fond.
    float e = ecl(l), v = e;
    if (clair) { if (e < 0.5) v = 0.25 + 0.25 * exp((e - 0.5) / 0.25); }
    else if (e > 0.075) v = 0.145 - 0.07 * exp((0.075 - e) / 0.07);
    float ec = ecl(teinte);
    l = lerp(l, teinte, abs(ec - e) < 1e-3 ? 0.0 : saturate((v - e) / (ec - e)));
    c = pow(l, 1.0 / 2.2);

    float f = dot(g, normalize(float2(-0.55, -1.0)));
    c *= 1.0 - 0.16 * u * u;
    c += smoothstep(1.6, 0.2, -rr(p, T, 22.0)) * (0.12 + 0.88 * f * f) * 0.68 + 0.1 * u * u * max(f, 0.0);
    // Un texte factice, pour juger la lecture.
    float2 k = p - float2(40.0, 60.0);
    float ligne = fmod(k.y, 32.0), mot = frac(sin(floor(k.y / 32.0) * 91.7 + floor(k.x / 60.0) * 47.3) * 4375.5);
    if (k.x > 0.0 && k.y > 0.0 && p.x < T.x - 40.0 && p.y < T.y - 40.0 && ligne < 8.0
        && fmod(k.x, 60.0) < 20.0 + 32.0 * mot && fmod(k.x, 7.0) < 5.0)
        c = clair ? float3(0.106, 0.078, 0.125) : float3(0.949, 0.961, 0.984);
    return float4(saturate(c) * a, a);
}
#endif
