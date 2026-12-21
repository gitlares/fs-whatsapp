//! Rows for the remaining fastframe menus. Native menus use AppKit actions.
use crate::theme::{self, Icon};
use fastframe_ui::{MenuItem, MenuUi};

pub fn item(menu: &mut MenuUi<'_>, icon: Option<Icon>, label: &str) -> bool {
    item_enabled(menu, icon, label, true)
}

pub fn item_enabled(menu: &mut MenuUi<'_>, icon: Option<Icon>, label: &str, enabled: bool) -> bool {
    let mut row = MenuItem::new(label).disabled(!enabled);
    if let Some(icon) = icon {
        row = row.icon(icon.menu_image());
    }
    let clicked = menu.add(row).clicked();
    theme::no_focus_ring_in_layer(menu.ui());
    enabled && clicked
}
