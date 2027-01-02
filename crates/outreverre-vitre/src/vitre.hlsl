// `POSE` assemble les fenêtres de derrière ; sans lui, on les regarde à travers la vitre.
Texture2D<float4> tS : register(t0);
SamplerState sS : register(s0);
cbuffer Zone : register(b0) {
    float4 uPose;    // rectangle posé, en pixels de la cible
    float2 uCible;   // taille de la cible
    float uDpr;
    float uMarge;    // la source dépasse la vitre d'autant, de chaque côté
    float4 uDoux;    // zone adoucie, en pixels à 100 %
    float uFlou;     // écart type du flou dans cette zone, 0 : net partout
    float uClair;    // 1 : fond clair, texte sombre
    float uCoin;     // rayon des coins de la fenêtre
    float uVide;
};

#ifdef POSE
float4 vs(uint i : SV_VertexID, out float2 uv : TEXCOORD0) : SV_Position {
    uv = float2(i & 1, i >> 1);
    float2 p = (uPose.xy + uv * uPose.zw) / uCible;
    return float4(p.x * 2.0 - 1.0, 1.0 - p.y * 2.0, 0.0, 1.0);
}
float4 ps(float4 pos : SV_Position, float2 uv : TEXCOORD0) : SV_Target {
    return tS.SampleLevel(sS, uv, 0.0);
}
#else
float4 vs(uint i : SV_VertexID) : SV_Position {
    float2 uv = float2(i & 1, i >> 1);
    return float4(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, 0.0, 1.0);
}

float rr(float2 p, float2 t, float k) {
    float2 h = t * 0.5, q = abs(p - h) - h + k;
    return length(max(q, 0.0)) + min(max(q.x, q.y), 0.0) - k;
}
float3 tap(float2 p, float niveau) {
    return tS.SampleLevel(sS, (p * uDpr + uMarge) / (uCible + 2.0 * uMarge), niveau).rgb;
}
float3 lin(float3 c) { return pow(max(c, 0.0), 2.2); }
float ecl(float3 c) { return dot(c, float3(0.2126, 0.7152, 0.0722)); }

// Seize points en spirale, sur une image réduite de moitié : assez pour un flou de trois pixels.
float3 doux(float2 p) {
    float3 s = 0.0;
    float n = 0.0;
    for (int i = 0; i < 16; i++) {
        float r = 2.2 * sqrt((i + 0.5) / 16.0), a = i * 2.399963;
        float w = exp(-0.5 * r * r);
        s += w * tap(p + r * uFlou * float2(cos(a), sin(a)), log2(max(uDpr, 1.0)) + 0.6);
        n += w;
    }
    return s / n;
}

float4 ps(float4 pos : SV_Position) : SV_Target {
    float2 p = pos.xy / uDpr, T = uCible / uDpr;
    float d = rr(p, T, 26.0), a = saturate(0.5 - rr(p, T, uCoin) * uDpr);
    float2 g = float2(rr(p + float2(0.7, 0.0), T, 26.0) - rr(p - float2(0.7, 0.0), T, 26.0),
                      rr(p + float2(0.0, 0.7), T, 26.0) - rr(p - float2(0.0, 0.7), T, 26.0));
    g /= max(length(g), 1e-4);
    float b = 26.0, u = 1.0 - saturate(-d / b);
    float q = max(1.0 - u * u * u, 0.01), h = pow(q, 1.0 / 3.0), sl = min(u * u / pow(q, 2.0 / 3.0), 3.0);
    float3 n = normalize(float3(g * sl, 1.0)), I = float3(0.0, 0.0, -1.0);
    float dep = h * b + 44.0;
    float3 r1 = refract(I, n, 1.0 / 1.465), r2 = refract(I, n, 1.0 / 1.5), r3 = refract(I, n, 1.0 / 1.545);
    float3 c = float3(tap(p + r1.xy / -r1.z * dep, 0.0).r, tap(p + r2.xy / -r2.z * dep, 0.0).g,
                      tap(p + r3.xy / -r3.z * dep, 0.0).b);
    if (uFlou > 0.0) {
        float k = saturate(0.5 - rr(p - uDoux.xy, uDoux.zw, 14.0) * uDpr);
        if (k > 0.0) c = lerp(c, doux(p + r2.xy / -r2.z * dep), k);
    }

    // Le verre ravive ce qu'il montre, comme le ferait un verre plein.
    c = saturate(lerp(ecl(c).xxx, c, 1.35));
    // Couleur du liseré : celle qui arrive au bord, à pleine clarté. Un fond gris donne du blanc.
    float3 vif = c / max(max(c.r, max(c.g, c.b)), 0.25);
    vif = lerp(vif, 1.0, 0.35);

    // Lumière fixe en haut à gauche, et son rappel en bas à droite. L'ombre du bord et le halo viennent
    // avant la teinte, qui garantit ainsi le contraste jusqu'au ras du bord ; seul le trait net passe après.
    float f = dot(g, normalize(float2(-0.55, -1.0))), dc = -rr(p, T, uCoin);
    float face = 0.3 + 0.7 * f * f;
    c *= 1.0 - (uClair > 0.5 ? 0.16 : 0.05) * u * u;
    c += vif * (0.20 * exp(-max(dc, 0.0) / 2.5) * face + u * u * (0.06 * max(f, 0.0) + 0.04 * max(-f, 0.0)));

    // Teinte : faible partout, plus forte seulement là où le texte l'exige. Mêmes seuils que le
    // verre tiré du fond d'écran, dans outreverre-hote.
    float3 l = lin(c), teinte = uClair > 0.5 ? float3(0.94, 0.92, 0.93) : float3(0.008, 0.012, 0.05);
    l = lerp(l, teinte, 0.06);
    // Un corps : devant du noir, le verre garde une lueur froide au lieu de disparaître.
    if (uClair < 0.5) l += float3(0.004, 0.006, 0.012);
    float e = ecl(l), v = e, ec = ecl(teinte);
    if (uClair > 0.5) { if (e < 0.5) v = 0.25 + 0.25 * exp((e - 0.5) / 0.25); }
    else if (e > 0.075) v = 0.145 - 0.07 * exp((0.075 - e) / 0.07);
    l = lerp(l, teinte, abs(ec - e) < 1e-3 ? 0.0 : saturate((v - e) / (ec - e)));
    c = pow(l, 1.0 / 2.2);

    c = lerp(c, vif, smoothstep(1.6, 0.2, dc) * face * 0.85);
    return float4(saturate(c) * a, a);
}
#endif
