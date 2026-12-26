mod backdrop;
mod card_finish;
mod glass_plate;
mod material_surface;
mod squircle;
mod surface_material;

pub use backdrop::{Backdrop, MaterialSurfaceData};
pub use card_finish::{CardFinish, projected_gradient_stops};
pub use glass_plate::{
    GlassBackdropFeed, GlassBackdropFrame, paint_glass_plate, paint_glass_region,
    paint_tinted_glass_plate,
};
pub use material_surface::{MaterialSurface, bake_card_material, baked_card_element};
pub use squircle::{
    paint_squircle_border, paint_squircle_fill, paint_squircle_image, paint_squircle_shadow, squircle_fill_path,
    squircle_inner_stroke_path, squircle_stroke_path,
};
pub use surface_material::{
    PorcelainKeys, native_materials_available, paint_porcelain, paint_surface_material, paint_surface_material_region,
    paint_surface_inset, paint_surface_shadow, prepare_porcelain,
};

#[cfg(test)]
mod glass_tests {
    use super::*;

    #[test]
    fn glass_frame_converts_to_bgra_without_changing_alpha() {
        let frame = GlassBackdropFrame::from_rgba(&forma_gpu::BlurredBackdrop {
            width: 1,
            height: 1,
            stamp: 24,
            rgba: vec![10, 20, 30, 40],
        })
        .unwrap();
        assert_eq!(frame.stamp, 24);
        assert_eq!(frame.image.as_bytes(0), Some(&[30, 20, 10, 40][..]));
    }
}
