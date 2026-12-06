//! PaletteForge_H の画面だけで使う色の名前（共通の色と大きさは `ui_theme.rs`。パレットの生成は `theme.rs`）。

use aviutl2_eframe::egui::Color32;

/// 8bit の RGB を画面の色にする（プレビューの見本。画面の配色ではなく、生成したパレットの色）
pub fn rgb8(r: u8, g: u8, b: u8) -> Color32 {
    Color32::from_rgb(r, g, b)
}
