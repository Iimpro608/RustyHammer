//! «Проём / вырез»: one entry on the strip for every way to make a hole in a block. Each way stays the tool it
//! was (its card, its result in the map); the row of chips on top of their cards switches between them.

use bevy_egui::egui;

use super::{Tool, UiState, theme, toolgroups};
use crate::cmds::Cmd;
use crate::icons::Icon;

pub struct Kind {
    /// The tool row or command id it is known by: what lessons, checks and the command search name.
    pub id: &'static str,
    pub label: &'static str,
    pub icon: Icon,
    pub tip: &'static str,
    pub cmd: Cmd,
    pub mode: Option<&'static str>,
}

pub static KINDS: &[Kind] = &[
    Kind { id: "build.opening", label: "Дверь или окно", icon: Icon::BuildOpening, tip: "Готовый проём нужного размера: дверь, окно, арка, ворота, люк. В стене «Строить» его потом можно сдвинуть или заделать; в любом другом блоке он режется насквозь", cmd: Cmd::ToolBuild, mode: Some("opening") },
    Kind { id: "tool.cutout", label: "Рамкой", icon: Icon::CutFrame, tip: "Растяните рамку на стене от угла до угла: прямоугольник, арка, круг или овал насквозь. Здесь же «Вычесть» — дыра по блоку своей формы", cmd: Cmd::ToolCutout, mode: None },
    Kind { id: "tool.hole", label: "Отверстие", icon: Icon::Hole, tip: "Круглое, квадратное или арка от середины, насквозь или на глубину; на любой грани блока", cmd: Cmd::ToolHole, mode: Some("hole") },
    Kind { id: "tool.shapecut", label: "Своя форма", icon: Icon::ShapeCut, tip: "Нарисуйте форму на грани блока — по углам или готовую — и вырежьте дыру или оставьте от блока только её", cmd: Cmd::ToolShapeCut, mode: Some("shape") },
    Kind { id: "tool.modelcut", label: "Под модель", icon: Icon::ModelCut, tip: "Дверь, окно или другая модель, вдвинутая в стену, получает проём точно под себя. Модель из каталога, поставленная в стену, получает его сразу", cmd: Cmd::ToolModelCut, mode: None },
];

/// The way in hand, if the tool is one of them.
pub fn now(tool: &Tool, build: crate::build::Kind, hole: bool) -> Option<&'static str> {
    match tool {
        Tool::Build if build == crate::build::Kind::Opening => Some("build.opening"),
        Tool::Cutout => Some("tool.cutout"),
        Tool::ModelCut => Some("tool.modelcut"),
        Tool::ShapeCut => Some(if hole { "tool.hole" } else { "tool.shapecut" }),
        _ => None,
    }
}

/// The way «Проём / вырез» takes: the one a lesson step points at by its old tile name, else the last used.
pub fn pick(last: &str, pointing: &[String]) -> &'static Kind {
    let named = toolgroups::folded_into("tool.cut").find(|d| pointing.iter().any(|p| *p == format!("tool:{}", d.label))).and_then(|d| KINDS.iter().find(|k| k.id == d.id));
    named.or_else(|| KINDS.iter().find(|k| k.id == last)).unwrap_or(&KINDS[0])
}

/// The chips on top of each way's card.
pub fn bar(ui: &mut egui::Ui, u: &mut UiState, build: crate::build::Kind) {
    let Some(cur) = now(&u.tool, build, u.shape.hole) else { return };
    u.cut_kind = cur;
    let r = ui.label(egui::RichText::new("Проём / вырез").strong().size(15.0));
    theme::mark(ui.ctx(), "cutkind:title", r.rect);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
        for k in KINDS {
            let r = theme::chip(ui, &u.icons, Some(k.icon), k.label, None, k.id == cur).on_hover_text(k.tip);
            theme::mark(ui.ctx(), format!("cutkind:{}", k.id), r.rect);
            if super::cutout::taken(&r) && k.id != cur {
                u.tg.mode_req = k.mode;
                u.extra.cmds.push(k.cmd);
            }
        }
    });
    ui.add_space(2.0);
    ui.separator();
}
