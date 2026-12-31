use solor::{Edges, Pixels, platform::WindowInsets};

// Phone sheets and inline search avoid the keyboard locally. Keep the page
// behind them at its normal size throughout the keyboard animation.
pub(super) fn page(mut insets: WindowInsets, phone: bool) -> Edges {
    if phone {
        insets.ime = Edges::default();
    }
    insets.effective()
}

pub(crate) fn keyboard_overlap(insets: &WindowInsets) -> Pixels {
    insets
        .effective()
        .bottom
        .saturating_sub(page(*insets, true).bottom)
}

#[cfg(test)]
mod tests {
    use super::*;
    use solor::px;

    #[test]
    fn phone_page_stays_fixed_while_only_the_input_surface_avoids_the_keyboard() {
        let mut insets = WindowInsets::default();
        insets.safe_area.top = px(32.);
        insets.safe_area.bottom = px(24.);
        for consumed in [0., 12., 48.] {
            insets.consumed.bottom = px(consumed);
            let safe = page(insets, true);
            assert_eq!(safe.top, px(32.));
            assert_eq!(safe.bottom, px((24. - consumed).max(0.)));
            for ime in [0., 20., 140., 310., 90., 0.] {
                insets.ime.bottom = px(ime);
                assert_eq!(page(insets, true), safe);
                assert_eq!(
                    safe.bottom + keyboard_overlap(&insets),
                    insets.effective().bottom
                );
                assert_eq!(page(insets, false), insets.effective());
            }
        }
    }
}
