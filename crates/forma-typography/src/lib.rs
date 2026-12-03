//! Type scale and line metrics shared by themes and components.

pub mod type_scale {
    pub const CAPTION: f32 = 11.0;
    pub const BODY_SMALL: f32 = 13.0;
    pub const BODY: f32 = 15.0;
    pub const HEADING: f32 = 20.0;
    pub const DISPLAY: f32 = 30.0;
    pub const HERO: f32 = 44.0;
}

pub const LINE_HEIGHT_RATIO: f32 = 1.5;

pub fn line_height(size: f32) -> f32 {
    size * LINE_HEIGHT_RATIO
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scale_is_ordered() {
        assert!(type_scale::CAPTION < type_scale::BODY_SMALL);
        assert!(type_scale::BODY_SMALL < type_scale::BODY);
        assert!(type_scale::BODY < type_scale::HEADING);
    }

    #[test]
    fn line_height_scales() {
        assert_eq!(line_height(12.0), 18.0);
    }
}
