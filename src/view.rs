//! PaletteForge_H の egui 画面（描くだけ。状態と操作は `model.rs`）。
//!
//! シード色を触ると 8x8 のプレビューと検証結果が更新される（計算し直すのは色が変わったときだけ）。
//! 「パレットに書き出す」で `Default/*.palette` を書き、色設定ウィンドウでパレットを
//! 切り替え直せば反映される（新規ファイルのときだけ再起動が要る）。
//! 本体の API を使わないので、テスト（1 フレームの測定）でも組み込む。

use std::time::Instant;

use aviutl2_eframe::egui;

use crate::color::to_hex;
use crate::colors;
use crate::egui_input::{self, NumberSpec};
use crate::line_edit::{hex_edit, line_edit};
use crate::model::{Action, Backend, Model, Target};
use crate::theme::{Palette, Report, SEMANTIC, STEP_NAMES};
use crate::ui_theme::{self, StatusKind};

const CELL: f32 = 21.0;
const ROW_LABEL_W: f32 = 86.0;
/// 狭いときの見本のマスの間隔
const NARROW_CELL_GAP: f32 = 2.0;
/// 台帳の 1 行の高さ（`show_rows` で見えている行だけを描くため、全行をこの高さにそろえる）
const LEDGER_ROW_H: f32 = ui_theme::MIN_HIT;
/// 色の名前の欄の幅
const LABEL_W: f32 = 104.0;
/// R・G・B の「文字と数値の欄」1 組の幅（狭いパネルでは組のまま次の行へ折り返す）
const RGB_PAIR_W: f32 = 60.0;
/// 編集の側がこれより低いときは、書き出し・削除の欄を下に固定せず、中身の続きに置く（固定すると色の欄が見えなくなる）
const PIN_ACTIONS_MIN_H: f32 = 420.0;

/// 状態の行の種類を、文から決める（モデルは文だけを持つ）。操作中で書けなかったのは警告、失敗・不正・消せないはエラー、
/// 反映・作成・書き直し・削除が済んだのは成功
fn status_kind(status: &str) -> StatusKind {
    if status.contains("操作中") || status.starts_with("名前を") {
        StatusKind::Warn
    } else if status.contains("失敗") || status.contains("不正") || status.contains("消せません") || status.contains("ありません") {
        StatusKind::Error
    } else if status.contains("を反映しました") || status.contains("新規作成しました") || status.contains("書き直しました") || status.contains("削除しました") {
        StatusKind::Ok
    } else {
        StatusKind::Info
    }
}

/// 色 1 行。ピッカーと hex 直接入力の両方から編集できる（hex は確定してから使う。`line_edit::hex_edit`）。
/// 狭いパネルでは折り返す
fn color_row(ui: &mut egui::Ui, label: &str, rgb: &mut [u8; 3]) {
    ui.horizontal_wrapped(|ui| {
        ui.add_sized([LABEL_W, ui_theme::MIN_HIT], egui::Label::new(label));
        egui::color_picker::color_edit_button_srgb(ui, rgb);
        hex_edit(ui, label, rgb);
        // R/G/B を数値でも入れられるようにする（打って入れるのは 0〜255、式も受ける。ここは画面の中の色だけで、本体へは書き出しの時に書く）
        for (i, name) in ["R", "G", "B"].iter().enumerate() {
            ui.allocate_ui_with_layout(egui::vec2(RGB_PAIR_W, ui_theme::MIN_HIT), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                ui.label(*name);
                egui_input::number_field(ui, &mut rgb[i], &NumberSpec::new(0.0..=255.0, 1.0).max_decimals(0));
            });
        }
    });
}

fn swatch_grid(ui: &mut egui::Ui, pal: &Palette, title: &str) {
    ui.vertical(|ui| {
        ui.label(egui::RichText::new(title).strong());
        // 行の名前と 8 マスが横に入らないときは、名前を行の上に置き、マスと間隔を残りの幅に合わせる
        let columns = STEP_NAMES.len() as f32;
        let narrow = ui.available_width() < ROW_LABEL_W + columns * (CELL + ui.spacing().item_spacing.x);
        let mut cell = CELL;
        if narrow {
            ui.spacing_mut().item_spacing.x = NARROW_CELL_GAP;
            cell = ((ui.available_width() - (columns - 1.0) * NARROW_CELL_GAP) / columns).floor().min(CELL);
        }
        ui.horizontal(|ui| {
            if !narrow {
                ui.add_space(ROW_LABEL_W);
            }
            for (i, name) in STEP_NAMES.iter().enumerate() {
                ui.add_sized(
                    [cell, 14.0],
                    egui::Label::new(egui::RichText::new(format!("{}", i + 1)).small()),
                )
                .on_hover_text(*name);
            }
        });
        for row in pal.rows.iter() {
            if narrow {
                ui.small(&row.role);
            }
            ui.horizontal(|ui| {
                if !narrow {
                    ui.add_sized(
                        [ROW_LABEL_W, CELL],
                        egui::Label::new(egui::RichText::new(&row.role).small()),
                    );
                }
                for (ci, sw) in row.colors.iter().enumerate() {
                    let (rect, resp) =
                        ui.allocate_exact_size(egui::vec2(cell, cell), egui::Sense::hover());
                    ui.painter().rect_filled(
                        rect,
                        egui::CornerRadius::same(2),
                        colors::rgb8(sw.rgb[0], sw.rgb[1], sw.rgb[2]),
                    );
                    // 文字はマウスが乗ったときだけ作る（64 マス x 2 枚を毎フレーム作らない）
                    resp.on_hover_ui(|ui| {
                        ui.label(format!("{} / {}\n#{}", row.role, STEP_NAMES[ci], to_hex(sw.rgb)));
                    });
                }
            });
        }
    });
}

fn report_block(ui: &mut egui::Ui, title: &str, rep: &Report) {
    if rep.issues.is_empty() {
        ui.colored_label(ui_theme::OK_TEXT, format!("{title}: 検証を通過"));
    } else {
        ui.colored_label(ui_theme::ERROR_TEXT, format!("{title}: 未通過 {} 件", rep.issues.len()));
        for i in rep.issues.iter().take(8) {
            ui.small(i);
        }
    }
}

/// 左の台帳。選ぶと色を読み込む
fn ledger_panel(ui: &mut egui::Ui, model: &mut Model, now: Instant) {
    ui.heading("台帳");
    ui.small("選ぶと、その色を読み込みます");
    if model.dirty() {
        ui.colored_label(ui_theme::WARN_TEXT, "● 書き出していない変更があります");
    }
    if let Some(a) = model.pending_action().filter(|a| a.is_switch()) {
        let label = match a {
            Action::LoadCore => "Core".to_string(),
            Action::LoadChara(n) => n.clone(),
            _ => "新しいキャラ".to_string(),
        };
        ui.colored_label(ui_theme::WARN_TEXT, format!("もう一度押すと、変更を捨てて {label} を開きます"));
    }
    ui.separator();
    // 一覧が長くても押せるように、一覧より上に置く
    if ui_theme::small_button(ui, "新しいキャラ").clicked() {
        model.click_new(now);
    }
    ui.add_space(4.0);
    ui.label(egui::RichText::new("固定").small());
    if ui
        .add_sized(
            [ui.available_width(), LEDGER_ROW_H],
            egui::Button::selectable(matches!(model.origin(), Some((Target::Core, _))), "Core"),
        )
        .clicked()
    {
        model.click_core(now);
    }
    ui.add_space(4.0);
    let total = model.ledger().characters.len();
    ui.label(egui::RichText::new(format!("キャラ（{total} 件）")).small());
    if total == 0 {
        ui.small("（未登録）");
        return;
    }
    // 絞り込み。打つたびに絞る（IME の変換中は絞らない）。入力中の Esc は入力前の文字に戻す
    let search = egui_input::search_field(ui, &mut model.filter_input, |t| {
        t.id(egui::Id::new(("line_edit", "ledger_filter")))
            .desired_width(f32::INFINITY)
            .hint_text("名前で絞り込む")
    });
    model.filter = search.query;
    let mut clicked: Option<String> = None;
    // 選ばれて見えるのは、色を読み込んだ（書き出した）先。上の「書き出し先」の切り替えでは変わらない
    let selected_name = match model.origin() {
        Some((Target::Chara, n)) => Some(n.to_string()),
        _ => None,
    };
    let visible = model.visible().to_vec();
    if visible.is_empty() {
        ui.small("（合うキャラがありません）");
        return;
    }
    // パネル全体が 1 つのスクロール（`draw`）の中にあるので、行は場所だけ取り、見えている行だけを描く
    // （v0.3.0 は一覧だけを `show_rows` にしていたので、パネルを低くすると上の見出しごと切れてスクロールできなかった）
    let characters = &model.ledger().characters;
    let width = ui.available_width();
    let spacing = ui.spacing().item_spacing.y;
    let clip = ui.clip_rect();
    let top = ui.cursor().top();
    let row_step = LEDGER_ROW_H + spacing;
    let first = (((clip.top() - top) / row_step).floor().max(0.0) as usize).min(visible.len());
    let last = ((((clip.bottom() - top) / row_step).ceil().max(0.0)) as usize + 1).min(visible.len());
    if first > 0 {
        ui.allocate_space(egui::vec2(width, first as f32 * row_step - spacing));
    }
    for &i in &visible[first..last.max(first)] {
        let e = &characters[i];
        let selected = selected_name.as_deref() == Some(e.name.as_str());
        let resp = ui.add_sized([width, LEDGER_ROW_H], egui::Button::selectable(selected, e.name.as_str()).truncate());
        if resp.clicked() {
            clicked = Some(e.name.clone());
        }
    }
    let rest = visible.len() - last.max(first);
    if rest > 0 {
        ui.allocate_space(egui::vec2(width, rest as f32 * row_step - spacing));
    }
    if let Some(name) = clicked {
        model.click_chara(&name, now);
    }
}

fn editor_panel(ui: &mut egui::Ui, model: &mut Model) {
    // 書き出し先だけを変える（色は読み込まない。読み込むのは左の台帳）
    ui.horizontal_wrapped(|ui| {
        ui.label("書き出し先")
            .on_hover_text("書き出す先だけを切り替えます（色を読み込むのは左の台帳で選んだとき）");
        ui.selectable_value(&mut model.target, Target::Core, "Core");
        ui.selectable_value(&mut model.target, Target::Chara, "キャラ");
        if model.target == Target::Chara {
            ui.label("名前");
            // 名前は書き出し・削除で使う。打っている途中では書き出し先を変えない
            line_edit(ui, "chara_name", &mut model.name, |t| t.desired_width(140.0))
                .0
                .on_hover_text("Enter かほかをクリックで確定、Esc で元に戻す");
        }
    });
    if let Some(names) = model.file_names() {
        ui.small(format!("ファイル: {} / {}", names[0], names[1]));
    } else {
        // 空はこれから入力する所なので警告の色、使えない文字はエラーの色
        let color = if model.name.trim().is_empty() { ui_theme::WARN_TEXT } else { ui_theme::ERROR_TEXT };
        ui.colored_label(color, model.name_message());
    }

    ui.separator();
    let seeds = &mut model.seeds;
    color_row(ui, "メイン", &mut seeds.main);
    color_row(ui, "サブ", &mut seeds.sub);
    color_row(ui, "アクセント", &mut seeds.accent);
    ui.horizontal_wrapped(|ui| {
        ui.add_sized([LABEL_W, ui_theme::MIN_HIT], egui::Label::new("ニュートラル彩度"));
        // スライダーの数値欄は Esc で戻せない（egui 0.36）ので、数値は別の欄に出す（`number_field`）
        let max = crate::theme::NEUTRAL_BIAS_MAX;
        // 狭いときはスライダーを次の行に送り、それでも入らなければ残りの幅に縮める
        if ui.available_size_before_wrap().x < ui.spacing().slider_width {
            ui.end_row();
        }
        ui.spacing_mut().slider_width = ui.spacing().slider_width.min(ui.available_size_before_wrap().x);
        let r = ui.add(egui::Slider::new(&mut model.seeds.neutral_bias, 0.0..=max).show_value(false));
        if let Some(n) = egui_input::wheel_number(ui, &r, model.seeds.neutral_bias as f64, max as f64 / 100.0, 0.0..=max as f64) {
            model.seeds.neutral_bias = n as _;
        }
        let spec = NumberSpec::new(0.0..=max, 0.0002).fixed_decimals(3).default_value(crate::theme::Seeds::default().neutral_bias);
        egui_input::number_field(ui, &mut model.seeds.neutral_bias, &spec);
    });

    let show = model.show_semantic;
    if ui.selectable_label(show, "セマンティック 4 色を編集").clicked() {
        model.show_semantic = !show;
    }
    if model.show_semantic {
        for (i, (key, _)) in SEMANTIC.iter().enumerate() {
            color_row(ui, key, &mut model.seeds.semantic[i]);
        }
    }

    // ここから下は色から計算した値（色が変わったときだけ作り直す）
    let preview = model.preview();
    for msg in &preview.clashes {
        ui.colored_label(ui_theme::WARN_TEXT, msg);
    }
    ui.separator();
    swatch_grid(ui, &preview.light, "Light");
    ui.add_space(8.0);
    swatch_grid(ui, &preview.dark, "Dark");
    ui.separator();
    report_block(ui, "Light", &preview.rep_light);
    report_block(ui, "Dark", &preview.rep_dark);
}

/// 書き出し・削除のボタンと、結果の文
fn action_panel(ui: &mut egui::Ui, model: &mut Model, backend: &mut dyn Backend, now: Instant) {
    let pending = model.pending_action().cloned();
    ui.horizontal_wrapped(|ui| {
        let export_label = if pending == Some(Action::Export) {
            egui::RichText::new("もう一度押すと上書き").color(ui_theme::ERROR_TEXT)
        } else {
            egui::RichText::new("パレットに書き出す")
        };
        if ui_theme::small_button(ui, export_label).clicked() {
            model.export(backend, now);
        }
        if model.dirty() {
            ui.colored_label(ui_theme::WARN_TEXT, "● 未書き出し");
        }
    });
    // 壊す操作（削除）は、書き出しのボタンから離して別の行に置く
    if model.target == Target::Chara {
        ui.add_space(ui_theme::GAP_DANGER);
        let delete_label = if pending == Some(Action::Delete) { "もう一度押すと削除" } else { "このキャラを削除" };
        if ui_theme::danger_button(ui, delete_label).clicked() {
            model.press_delete(backend, now);
        }
        ui.add_space(ui_theme::GAP_ITEM);
    }
    let kind = status_kind(&model.status);
    if kind == StatusKind::Info {
        ui.add(egui::Label::new(egui::RichText::new(model.status.as_str()).small()).wrap());
    } else {
        ui_theme::status_label(ui, kind, model.status.clone());
    }
}

/// 1 フレーム分を描く
pub fn draw(ui: &mut egui::Ui, model: &mut Model, backend: &mut dyn Backend, now: Instant) {
    // 変換の確定の Enter を、欄の確定や実行に使わない
    egui_input::drop_ime_enter(ui.ctx());
    // 押せる所（ボタン・数値の欄・入力欄）の当たり判定を 24px 以上にする
    ui.spacing_mut().interact_size.y = ui_theme::MIN_HIT;
    model.tick(now);
    if let Some(left) = model.pending_left(now) {
        // 確かめの待ちが切れたら表示を戻す
        ui.ctx().request_repaint_after(left);
    }

    egui::Panel::left("ledger")
        .default_size(180.0)
        .resizable(true)
        .show(ui, |ui| {
            // 見出し・Core・絞り込みも含めてスクロールする（パネルを低くしても下まで届く）
            egui::ScrollArea::vertical().id_salt("ledger_scroll").auto_shrink([false, false]).show(ui, |ui| ledger_panel(ui, model, now));
        });

    // 中央パネルは最後に追加する（ルール au2-rs-plugin「egui レイアウト」）
    egui::CentralPanel::default().show(ui, |ui| {
        // 書き出し・削除と結果の文は下に固定し、色の欄と見本だけをスクロールする。低いパネルでは中身の続きに置く
        let pinned = ui.available_height() >= PIN_ACTIONS_MIN_H;
        let shown = (model.dirty(), model.target, model.name.clone(), model.status.clone());
        if pinned {
            let margin = egui::Margin { left: 0, right: 0, top: ui_theme::GAP_SECTION as i8, bottom: 0 };
            egui::Panel::bottom("actions")
                .frame(egui::Frame::NONE.inner_margin(margin))
                .show(ui, |ui| action_panel(ui, model, backend, now));
        }
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            editor_panel(ui, model);
            if !pinned {
                ui.separator();
                action_panel(ui, model, backend, now);
            }
        });
        // 下の欄は色の欄より先に描くので、このフレームの入力で表示が変わったらもう 1 回描く
        if pinned && shown != (model.dirty(), model.target, model.name.clone(), model.status.clone()) {
            ui.ctx().request_repaint();
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::ApplyError;
    use crate::storage::{Entry, Ledger};
    use crate::theme::Seeds;

    struct NullBackend;

    impl Backend for NullBackend {
        fn apply_palette(&mut self, _: &str, _: &Palette) -> Result<(), ApplyError> {
            Ok(())
        }
        fn palette_exists(&self, _: &str) -> bool {
            false
        }
        fn write_palette(&mut self, _: &str, _: &Palette) -> anyhow::Result<()> {
            Ok(())
        }
        fn remove_palette(&mut self, _: &str) -> anyhow::Result<bool> {
            Ok(false)
        }
        fn update_ledger(&mut self, change: &mut dyn FnMut(&mut Ledger)) -> anyhow::Result<Ledger> {
            let mut l = Ledger::default();
            change(&mut l);
            Ok(l)
        }
    }

    fn key(k: egui::Key) -> egui::Event {
        egui::Event::Key {
            key: k,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }
    }

    /// 1 フレーム回す。テクスチャの差分を片付けてから捨てる（デバッグビルドの debug_assert）
    fn frame(ctx: &egui::Context, m: &mut Model, events: Vec<egui::Event>) {
        let raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(900.0, 700.0))),
            events,
            ..Default::default()
        };
        let mut out = ctx.run_ui(raw, |ui| draw(ui, m, &mut NullBackend, Instant::now()));
        out.textures_delta.clear();
    }

    fn model(n: usize) -> Model {
        let mut ledger = Ledger::default();
        for i in 0..n {
            ledger.upsert(Entry::from_seeds(&format!("キャラ{i:04}"), &Seeds::default()));
        }
        Model::new(ledger)
    }

    /// Tab で `id` の欄までフォーカスを送る（`request_focus` では egui が「前から持っていた」とみなし、`gained_focus` が立たない）
    fn tab_to(ctx: &egui::Context, m: &mut Model, id: egui::Id) {
        for _ in 0..10 {
            if ctx.memory(|mem| mem.has_focus(id)) {
                return;
            }
            frame(ctx, m, vec![key(egui::Key::Tab)]);
        }
        panic!("Tab で欄までフォーカスが届かない");
    }

    /// 打つたびに絞り、Esc で入力前の文字に戻す。IME の変換中は絞らない
    #[test]
    fn filter_narrows_while_typing_and_escape_reverts() {
        let ctx = egui::Context::default();
        let mut m = model(300);
        let id = egui::Id::new(("line_edit", "ledger_filter"));
        frame(&ctx, &mut m, vec![]);
        tab_to(&ctx, &mut m, id);
        frame(&ctx, &mut m, vec![egui::Event::Text("0299".into())]);
        assert_eq!(m.filter, "0299");
        assert_eq!(m.visible(), &[299]);
        frame(&ctx, &mut m, vec![key(egui::Key::Escape)]);
        assert!(m.filter.is_empty(), "Esc で入力前の文字に戻す");
        assert_eq!(m.visible().len(), 300);
        frame(&ctx, &mut m, vec![]);
        assert!(m.filter.is_empty());
        // Enter で確定すると、フォーカスが外れても絞ったまま
        tab_to(&ctx, &mut m, id);
        frame(&ctx, &mut m, vec![egui::Event::Text("001".into())]);
        frame(&ctx, &mut m, vec![key(egui::Key::Enter)]);
        frame(&ctx, &mut m, vec![]);
        assert_eq!(m.filter_input, "001");
        // 「001」を続けて含む キャラ0001 と キャラ0010〜0019 が先に並び、そのあとに離れた一致（0 が 2 つと 1）が続く
        let names: Vec<String> = m.visible().to_vec().iter().map(|&i| m.ledger().characters[i].name.clone()).collect();
        assert!(names[..11].iter().all(|n| n.contains("001")), "{names:?}");
        assert!(names[11..].iter().all(|n| !n.contains("001")));
    }

    /// 変換中（確定していない文字）は絞らず、確定してから絞る
    #[test]
    fn filter_waits_for_ime_commit() {
        let ctx = egui::Context::default();
        let mut m = model(300);
        let id = egui::Id::new(("line_edit", "ledger_filter"));
        frame(&ctx, &mut m, vec![]);
        tab_to(&ctx, &mut m, id);
        frame(&ctx, &mut m, vec![egui::Event::Ime(egui::ImeEvent::Preedit { text: "ｷｬﾗ".into(), active_range_chars: None })]);
        assert!(m.filter.is_empty(), "変換中は絞らない");
        assert_eq!(m.visible().len(), 300);
        frame(&ctx, &mut m, vec![egui::Event::Ime(egui::ImeEvent::Commit("0299".into()))]);
        assert_eq!(m.filter, "0299", "確定したら絞る");
    }

    #[test]
    fn status_kinds() {
        assert_eq!(status_kind("2 枚を新規作成しました。反映には AviUtl2 の再起動が要ります"), StatusKind::Ok);
        assert_eq!(status_kind("書き出し失敗: x"), StatusKind::Error);
        assert_eq!(status_kind("1 枚は本体が操作中（ドラッグ中・出力中など）で書けませんでした"), StatusKind::Warn);
        assert_eq!(status_kind("台帳を読み込みました"), StatusKind::Info);
    }
}
