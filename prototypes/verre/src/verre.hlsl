// Portage de docs/reference/verre.frag.glsl. Écarts assumés avec la référence :
//  - un quadrilatère par forme, au lieu d'une passe plein écran qui teste cinq formes ;
//  - sortie en alpha prémultiplié, ombre comprise, comme l'exige une fenêtre composée ;
//  - la source peut être une zone de l'écran (uOrigine, uSource), pas seulement l'écran entier.
#ifndef ECHANTILLONS
#define ECHANTILLONS 32
#endif
// CENTRE_SIMPLE : au centre, plan, les trois canaux visent le même point. Un seul flou suffit,
// au lieu de trois, et le résultat est identique.
#ifndef CENTRE_SIMPLE
#define CENTRE_SIMPLE 1
#endif
// PREPARE : le centre lit une image floutée d'avance à demi-définition (t1). Les bords,
// où le flou varie, gardent la spirale. Demandé forme par forme, par uM.w.
#ifndef PREPARE
#define PREPARE 0
#endif

Texture2D<float4> tS : register(t0);
Texture2D<float4> tF : register(t1);
SamplerState sS : register(s0);

cbuffer Scene : register(b0) {
    float2 uEcran;   // taille de la cible, en pixels logiques
    float uDpr;
    float uRef;      // force de la réfraction, 1 par défaut
    float2 uOrigine; // coin de la source, en pixels logiques d'écran
    float2 uSource;  // taille de la source, en pixels logiques
    float3 uT;       // teinte : couleur profonde du fond
    float uL;        // 1 pour une ambiance claire
    float3 uTc;      // couleur de la zone de contenu
    float uCl;       // réglage « clair » à « dense », 1 par défaut
    uint uAplat;     // 1 : repli sans verre
    float3 _vide;
};
cbuffer Forme : register(b1) {
    float4 uR;       // x, y, largeur, hauteur
    float4 uM;       // rayon, flou, teinte, 1 si un flou est préparé
    float4 uZone;    // zone de contenu ; largeur nulle si absente
    float4 uZm;      // rayon de la zone, densité
};

static const float MARGE = 70.0; // portée de l'ombre

float4 vs_forme(uint i : SV_VertexID) : SV_Position {
    float2 c = float2(i & 1, i >> 1);
    float2 p = lerp(uR.xy - MARGE, uR.xy + uR.zw + MARGE, c);
    return float4(p.x / uEcran.x * 2.0 - 1.0, 1.0 - p.y / uEcran.y * 2.0, 0.0, 1.0);
}

float rr(float2 p, float4 r, float k) {
    float2 h = r.zw * 0.5, q = abs(p - r.xy - h) - h + k;
    return length(max(q, 0.0)) + min(max(q.x, q.y), 0.0) - k;
}

float3 tap(float2 p, float l) {
    return tS.SampleLevel(sS, clamp((p - uOrigine) / uSource, 0.001, 0.999), l).rgb;
}

// Spirale d'échantillons sur un niveau réduit.
float3 frost(float2 p, float s) {
    float3 c = tap(p, 0.0);
    [branch] if (s < 0.6) return c;
    c = 0.0;
    float l = max(log2(s * uDpr * 0.42 * sqrt(32.0 / ECHANTILLONS)), 0.0), w = 0.0;
    [loop] for (int i = 0; i < ECHANTILLONS; i++) {
        float f = (float(i) + 0.5) / ECHANTILLONS, r = sqrt(f) * s * 1.6, a = float(i) * 2.39996, g = exp(-f * 1.8);
        float sa, ca;
        sincos(a, sa, ca);
        c += tap(p + float2(ca, sa) * r, l) * g;
        w += g;
    }
    return c / w;
}

#ifdef FLOU_SEUL
// Prépare l'image floutée : uR.zw est la taille de la cible, en pixels.
float4 vs(uint i : SV_VertexID) : SV_Position {
    return float4((i & 1) * 2.0 - 1.0, 1.0 - (i >> 1) * 2.0, 0.0, 1.0);
}
float4 ps(float4 pos : SV_Position) : SV_Target {
    return float4(frost(uOrigine + pos.xy / uR.zw * uSource, uM.y), 1.0);
}
#else
float4 vs(uint i : SV_VertexID) : SV_Position { return vs_forme(i); }

float4 ps(float4 pos : SV_Position) : SV_Target {
    float2 p = pos.xy / uDpr;
    float d = rr(p, uR, uM.x);
    float sd = rr(p - float2(0.0, 10.0), uR, uM.x);
    float ombre = (uL > 0.5 ? 0.16 : 0.42) * exp(-max(sd, 0.0) / 20.0);
    float a = saturate(0.5 - d * uDpr);
    if (a <= 0.0) return float4(0.0, 0.0, 0.0, ombre * step(d, MARGE));

    float2 g = float2(rr(p + float2(0.7, 0.0), uR, uM.x) - rr(p - float2(0.7, 0.0), uR, uM.x),
                      rr(p + float2(0.0, 0.7), uR, uM.x) - rr(p - float2(0.0, 0.7), uR, uM.x));
    g /= max(length(g), 1e-4);

    // Bord convexe de 26 px au plus, n = 1,5. Le centre est plan, donc sans déviation.
    float b = min(26.0, 0.42 * min(uR.z, uR.w)), t = saturate(-d / b), u = 1.0 - t;
    float q = max(1.0 - u * u * u * u, 0.01), h = pow(q, 0.25), sl = min(u * u * u / pow(q, 0.75), 3.0);

    float3 c;
    [branch] if (uAplat != 0) {
        c = uT;
    } else {
        float s = lerp(0.4, uM.y, smoothstep(0.2, 1.0, t));
        [branch] if (CENTRE_SIMPLE && u <= 0.0) {
            [branch] if (PREPARE && uM.w > 0.5)
                c = tF.SampleLevel(sS, (p - uOrigine) / uSource, 0.0).rgb;
            else
                c = frost(p, s);
        } else {
            float3 n = normalize(float3(g * sl, 1.0)), I = float3(0.0, 0.0, -1.0);
            float dep = (h * b + 44.0) * uRef;
            float3 r1 = refract(I, n, 1.0 / 1.48), r2 = refract(I, n, 1.0 / 1.5), r3 = refract(I, n, 1.0 / 1.525);
            c = float3(frost(p + r1.xy / -r1.z * dep, s).r,
                       frost(p + r2.xy / -r2.z * dep, s).g,
                       frost(p + r3.xy / -r3.z * dep, s).b);
        }
        float lu = dot(c, float3(0.3, 0.59, 0.11));
        c = max(lerp(lu.xxx, c, 1.35), 0.0);
        c = lerp(c, uT, clamp(uM.z * uCl, 0.0, 0.95) * lerp(0.15, 1.0, t * t * (3.0 - 2.0 * t)));
    }
    if (uZone.z > 0.0) {
        float z = saturate(0.5 - rr(p, uZone, uZm.x) * uDpr);
        c = lerp(c, uTc, z * clamp(uZm.y * uCl, 0.0, 0.95));
    }
    // Lumière fixe : liseré fin en haut à gauche, rappel en bas à droite.
    float f = dot(g, normalize(float2(-0.55, -1.0)));
    float rim = smoothstep(1.6, 0.2, -d) * (0.12 + 0.88 * f * f);
    c += rim * (uL > 0.5 ? 0.7 : 0.68);
    if (uAplat == 0) c += 0.1 * u * u * max(f, 0.0) + 0.05 * u * u * max(-f, 0.0);
    c = saturate(c);
    return float4(c * a, 1.0 - (1.0 - ombre) * (1.0 - a));
}
#endif
