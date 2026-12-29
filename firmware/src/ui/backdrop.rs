use embedded_graphics::pixelcolor::Rgb565;
use embedded_graphics::prelude::*;
use embedded_graphics::primitives::Rectangle;

use super::SCREEN_W;

/// Clean solid black menu background for HXZ Tactical Amber theme.
pub(crate) fn draw_backdrop<D>(
    lcd: &mut D,
    _read: &mut dyn FnMut(u32, &mut [u8]),
    y: i32,
    h: i32,
) where
    D: DrawTarget<Color = Rgb565>,
{
    if h <= 0 {
        return;
    }
    lcd.fill_solid(
        &Rectangle::new(Point::new(0, y), Size::new(SCREEN_W as u32, h as u32)),
        Rgb565::BLACK,
    )
    .ok();
}
