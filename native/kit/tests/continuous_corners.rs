//! Walk r4 (owner, Nov 28: "Apple ... don't use regular rounding ... the curve isn't a regular curve"): every rounded
//! quad draws continuous corners (a squircle, Figma's corner smoothing at 60%) in GPUI's quad shader on both renderers,
//! cut back as a corner nears half its shape so a circle or a capsule stays one. The shader sources are read here; the
//! corner's geometry is checked through the same formulas.

use std::path::Path;

fn shader(rel: &str) -> String {
    std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../vendor").join(rel)).expect("the vendored shader")
}

/// The fragment body of the quad shader: from its name to the next top-level function.
fn quad_fragment(src: &str) -> &str {
    let at = src.find("quad_fragment(").expect("a quad fragment");
    let rest = &src[at..];
    &rest[..rest.find("\n}\n").expect("its end")]
}

#[test]
fn both_quad_shaders_draw_continuous_corners() {
    for rel in ["gpui-pre-apple/src/shaders.metal", "gpui-pre-windows/src/shaders.hlsl"] {
        let src = shader(rel);
        let frag = quad_fragment(&src);
        assert!(frag.contains("continuous_extent(corner_radius, half_size)"), "{rel}: the quad's corner runs past its radius");
        assert!(frag.contains("corner_to_point + corner_extent"), "{rel}: over the smoothed extent");
        assert!(frag.contains("continuous_sdf_impl(corner_center_to_point, corner_extent, corner_n)"), "{rel}: along a superellipse");
        assert!(!frag.contains("quad_sdf_impl("), "{rel}: no plain arc left in the quad");
        let sdf = &src[src.find("float quad_sdf(").expect("quad_sdf")..];
        let sdf = &sdf[..sdf.find("\n}\n").unwrap()];
        assert!(sdf.contains("continuous_sdf_impl("), "{rel}: rounded images and shadow clips take the same corner");
        assert!(src.contains("clamp(min(half_size.x, half_size.y) / corner_radius - 1.0, 0.0, 0.6)"), "{rel}: 60% smoothing, cut back near a capsule");
    }
}

/// The shader's smoothing for a corner of `r` on a shape whose shorter half is `half`.
fn smoothing(r: f32, half: f32) -> f32 {
    (half / r - 1.0).clamp(0.0, 0.6)
}

fn exponent(r: f32, extent: f32) -> f32 {
    if extent <= r { 2.0 } else { -1.0 / (1.0 - 0.29289322 * r / extent).log2() }
}

#[test]
fn the_corner_keeps_circles_and_capsules_and_meets_the_arc_at_its_middle() {
    // A 30 tall pill (radius 15) and a 32 circle stay round: no smoothing, a plain circle's exponent.
    assert_eq!(smoothing(15.0, 15.0), 0.0);
    assert_eq!(exponent(16.0, 16.0 * (1.0 + smoothing(16.0, 16.0))), 2.0);
    // A card (radius 12 on a 200 tall box) runs its curve 1.6 radii along each edge.
    let (r, s) = (12.0, smoothing(12.0, 100.0));
    assert!((s - 0.6).abs() < 1e-6);
    let extent = r * (1.0 + s);
    let n = exponent(r, extent);
    assert!(n > 3.0 && n < 4.0, "a squircle, not an arc: n = {n}");
    // Its diagonal point sits where the plain arc's does (the arc's middle, r(1 - 1/sqrt 2) in from the corner).
    let in_from_corner = extent * (1.0 - 2f32.powf(-1.0 / n));
    assert!((in_from_corner - r * (1.0 - std::f32::consts::FRAC_1_SQRT_2)).abs() < 1e-3, "{in_from_corner}");
    // Between one radius and the extent from the corner the arc is still straight edge; the squircle already leaves
    // it, gently: the curve eases in instead of starting at once.
    let x = 1.3 * r;
    let inset = extent - extent * (1.0 - ((extent - x) / extent).powf(n)).powf(1.0 / n);
    assert!(inset > 0.0 && inset < 0.1 * r, "{inset}");
}
