// Colour-space helpers.

fn srgb_encode(c: vec3f) -> vec3f {
    let lo = c * 12.92;
    let hi = 1.055 * pow(max(c, vec3f(0.0)), vec3f(1.0 / 2.4)) - 0.055;
    return select(hi, lo, c <= vec3f(0.0031308));
}

fn srgb_decode(c: vec3f) -> vec3f {
    let lo = c / 12.92;
    let hi = pow((max(c, vec3f(0.0)) + 0.055) / 1.055, vec3f(2.4));
    return select(hi, lo, c <= vec3f(0.04045));
}

// The one tone mapper (the world's in post.wgsl, the portrait's), built into Unreal's look-up
// table pass: not Unreal's film curve but AgX. The
// scene's colour goes to ACES AP1 by Unreal's matrix, from AP1 to linear Rec.709 by a matrix
// without white adaptation, through AgX (inset, log2 over −12.47393…4.026069 stops, its
// contrast polynomial, outset, a 2.2 power), back to AP1 the same way and out by Unreal's AP1
// to sRGB. The colour grading between the first two steps is at its defaults (identity).
// Linear in, linear out.
fn agx_tone(linear: vec3f) -> vec3f {
    let ap1 = vec3f(
        dot(vec3f(0.613191, 0.339512, 0.0473663), linear),
        dot(vec3f(0.0702069, 0.916336, 0.01345), linear),
        dot(vec3f(0.0206189, 0.109567, 0.869607), linear),
    );
    let rec = vec3f(
        dot(vec3f(1.73125, -0.604043, -0.0801077), ap1),
        dot(vec3f(-0.131619, 1.13484, -0.00867943), ap1),
        dot(vec3f(-0.0245683, -0.12575, 1.06564), ap1),
    );
    let inset = vec3f(
        dot(rec, vec3f(0.842479, 0.0784336, 0.0792237)),
        dot(rec, vec3f(0.0423282, 0.878469, 0.0791661)),
        dot(rec, vec3f(0.0423757, 0.0784336, 0.879143)),
    );
    let stops = clamp(log2(max(inset, vec3f(1e-6))), vec3f(-12.4739), vec3f(4.02607)) + 12.4739;
    let x = stops * 0.0606061;
    let x2 = x * x;
    let x4 = x2 * x2;
    let curve = 15.5 * x4 * x2 - 40.14 * x4 * x + 31.96 * x4 - 6.868 * x2 * x + 0.4298 * x2
        + stops * 0.00721818 - 0.00232;
    let outset = vec3f(
        dot(curve, vec3f(1.19688, -0.0980209, -0.0990297)),
        dot(curve, vec3f(-0.0528969, 1.1519, -0.0989612)),
        dot(curve, vec3f(-0.0529716, -0.0980434, 1.15107)),
    );
    let shown = pow(max(outset, vec3f(0.0)), vec3f(2.2));
    let back = vec3f(
        dot(vec3f(0.603203, 0.326327, 0.0479841), shown),
        dot(vec3f(0.0701292, 0.919895, 0.0127605), shown),
        dot(vec3f(0.0221824, 0.116076, 0.940793), shown),
    );
    return max(vec3f(
        dot(vec3f(1.70505, -0.621791, -0.0832584), back),
        dot(vec3f(-0.130257, 1.1408, -0.0105485), back),
        dot(vec3f(-0.0240033, -0.128969, 1.15297), back),
    ), vec3f(0.0));
}
