//! The native cropper sends movement in source pixels. Always resolve
//! the handle against the staged picture before changing the crop.
use crate::app::App;
use crate::model::{Action, CropEdge, PictureEdit};

pub(super) fn command(app: &mut App, kind: i32, dx: f64, dy: f64) {
    match kind {
        10 => app.actions.push(Action::CancelPictureEdit),
        11 => app.actions.push(Action::ApplyPictureEdit),
        _ => {
            if let Some(edit) = app.picture_edit.take() {
                app.picture_edit = Some(change(edit, kind, dx, dy))
            }
        }
    }
}

fn change(mut edit: PictureEdit, kind: i32, dx: f64, dy: f64) -> PictureEdit {
    use CropEdge::*;
    match kind {
        12 | 13 => edit.turned(kind == 13),
        14 => edit.reset(),
        20..=28 if dx.is_finite() && dy.is_finite() => {
            let edge = [
                Inside,
                Left,
                Right,
                Top,
                Bottom,
                TopLeft,
                TopRight,
                BottomLeft,
                BottomRight,
            ][(kind - 20) as usize];
            let (w, h) = edit.displayed_size();
            edit.crop = edit
                .crop
                .drag(edge, dx.round() as i64, dy.round() as i64, w, h);
            edit
        }
        _ => edit,
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_handles_work_in_turned_pixel_space() {
        let edit = PictureEdit::new(
            4,
            crate::model::PictureSource::File("fixture".into()),
            640,
            320,
        );
        let turned = change(edit.clone(), 13, 0., 0.);
        let resized = change(turned, 25, 32., 64.);
        assert_eq!((resized.crop.width, resized.crop.height), (288, 576));
        let moved = change(resized, 20, -128., -128.);
        assert_eq!((moved.crop.x, moved.crop.y), (0, 0));
        assert_eq!(change(moved, 14, 0., 0.), edit);
    }
}
