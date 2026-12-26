//! Filtered indices refer to the result list, never to the unfiltered actions.
use forma_ui::{
    Button, ButtonVariant, CommandPalette, ControlMetrics, IconKind, IconSource, ListItem,
    ScrollModel, SearchInput, SurfaceMaterial, VirtualList,
};
use gpui::{AnyElement, Context, Entity, KeyDownEvent, Window, div, prelude::*, px};

use super::{COMMAND, MENU};
use crate::{Showcase, ui};

const ROW: f32 = 38.;
const GAP: f32 = 2.;
// CommandPalette::size reserves 74 logical pixels above its list.
const HEADER: f32 = 74.;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Command {
    Theme(bool),
    Reduced(bool),
    Finish(SurfaceMaterial),
    Center,
}

impl Command {
    pub(super) fn name(self) -> String {
        match self {
            Self::Theme(true) => "切换到暖白".into(),
            Self::Theme(false) => "切换到石墨".into(),
            Self::Reduced(true) => "开启减少动效".into(),
            Self::Reduced(false) => "恢复完整动效".into(),
            Self::Finish(finish) => format!("使用{}", finish.name_zh()),
            Self::Center => "浮动窗口居中".into(),
        }
    }

    fn group(self) -> &'static str {
        match self {
            Self::Theme(_) => "主题",
            Self::Reduced(_) => "动效",
            Self::Finish(_) => "材质",
            Self::Center => "窗口",
        }
    }

    fn keywords(self) -> &'static str {
        match self {
            Self::Theme(true) => "白色 浅色 light warm white theme",
            Self::Theme(false) => "黑色 深色 dark graphite theme",
            Self::Reduced(true) => "简化 关闭动画 reduce motion",
            Self::Reduced(false) => "开启动画 full motion",
            Self::Finish(finish) => finish.id(),
            Self::Center => "复位 居中 center window",
        }
    }

    fn matches(self, query: &str) -> bool {
        let text = format!("{} {} {}", self.name(), self.group(), self.keywords());
        query.split_whitespace().all(|part| text.contains(part))
    }
}

pub(super) struct Commands {
    pub(super) visible: Vec<Command>,
    selected: Option<usize>,
    scroll: ScrollModel,
}

impl Commands {
    pub(super) fn new() -> Self {
        let mut result = Self {
            visible: Vec::new(),
            selected: None,
            scroll: ScrollModel::new(238., 0.),
        };
        result.filter("");
        result
    }

    pub(super) fn filter(&mut self, input: &str) {
        let query = input.to_lowercase();
        self.visible = [
            Command::Theme(true),
            Command::Theme(false),
            Command::Reduced(true),
            Command::Reduced(false),
        ]
        .into_iter()
        .chain(SurfaceMaterial::CHOICES.map(Command::Finish))
        .chain([Command::Center])
        .filter(|item| item.matches(&query))
        .collect();
        self.selected = (!self.visible.is_empty()).then_some(0);
        self.scroll
            .set_content(VirtualList::new(self.visible.len(), ROW, GAP).total_extent());
        self.scroll.scroll_to(0.);
    }

    fn navigate(&mut self, key: &str, editing: bool) -> bool {
        let Some(current) = self.selected else {
            return false;
        };
        let last = self.visible.len() - 1;
        let page = ((self.scroll.viewport + GAP) / (ROW + GAP)).floor().max(1.) as usize;
        let next = match key {
            "up" => current.saturating_sub(1),
            "down" => (current + 1).min(last),
            "pageup" => current.saturating_sub(page),
            "pagedown" => (current + page).min(last),
            // When editing, these two keys belong to the text cursor.
            "home" if !editing => 0,
            "end" if !editing => last,
            _ => return false,
        };
        self.selected = Some(next);
        let top = next as f32 * (ROW + GAP);
        let bottom = top + ROW;
        if top < self.scroll.offset {
            self.scroll.scroll_to(top);
        } else if bottom > self.scroll.offset + self.scroll.viewport {
            self.scroll.scroll_to(bottom - self.scroll.viewport);
        }
        true
    }
}

pub(super) fn search(cx: &mut Context<Showcase>) -> Entity<SearchInput> {
    let host = cx.weak_entity();
    cx.new(move |cx| {
        let mut search = SearchInput::new(
            "showcase:ov:command:search".into(),
            "搜索主题、动效、材质或窗口",
            forma_ui::ControlPalette::DARK,
            cx,
        )
        .flat();
        // SearchInput owns its editor. Do not read either entity recursively
        // from the text-change callback, including during an IME edit.
        search.set_on_change(move |query, _, cx| {
            let _ = host.update(cx, |this, cx| {
                this.overlay.commands.filter(query);
                cx.notify();
            });
        });
        search
    })
}

impl Showcase {
    pub(super) fn menu_actions(&self) -> [Command; 2] {
        [Command::Theme(!self.light), Command::Reduced(!self.reduced)]
    }

    pub(super) fn execute_overlay_action(
        &mut self,
        source: usize,
        row: usize,
        cx: &mut Context<Self>,
    ) {
        if !self.overlay.interactive(source, cx) {
            return;
        }
        let action = match source {
            COMMAND => self.overlay.commands.visible.get(row).copied(),
            MENU => self.menu_actions().get(row).copied(),
            _ => None,
        };
        let Some(action) = action else {
            return;
        };
        self.close_overlay(source, cx);
        match action {
            Command::Theme(light) if light != self.light => self.toggle_theme(cx),
            Command::Reduced(reduced) if reduced != self.reduced => self.toggle_reduced(cx),
            Command::Finish(finish) => self.overlay.finish = finish,
            Command::Center => self.overlay.position = None,
            _ => {}
        }
        self.overlay.last = match action {
            Command::Theme(true) => "已切换到暖白".into(),
            Command::Theme(false) => "已切换到石墨".into(),
            Command::Reduced(true) => "已开启减少动效".into(),
            Command::Reduced(false) if cx.reduce_motion() => "已跟随系统减少动效".into(),
            Command::Reduced(false) => "已恢复完整动效".into(),
            Command::Finish(finish) => format!("对话框和浮窗已采用{}", finish.name_zh()),
            Command::Center => "浮动窗口已居中".into(),
        };
        self.say(self.overlay.last.clone());
        cx.notify();
    }

    fn command_key(&mut self, event: &KeyDownEvent, editing: bool, cx: &mut Context<Self>) {
        if event.keystroke.modifiers.modified()
            || !self.overlay.interactive(COMMAND, cx)
            || self.overlay.search.read(cx).is_composing(cx)
        {
            return;
        }
        let key = event.keystroke.key.as_str();
        if key == "enter" || !editing && key == "space" {
            cx.stop_propagation();
            if !event.is_held
                && let Some(row) = self.overlay.commands.selected
            {
                self.execute_overlay_action(COMMAND, row, cx);
            }
        } else if self.overlay.commands.navigate(key, editing) {
            cx.stop_propagation();
            cx.notify();
        }
    }

    pub(super) fn command_panel(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let p = self.palette();
        let m = ControlMetrics::DEFAULT;
        let size = window.viewport_size();
        let width = (f32::from(size.width) - 40.).clamp(240., 496.);
        let height = (f32::from(size.height) - 108.).clamp(160., 312.);
        let search = self.overlay.search.clone();
        search.update(cx, |field, cx| {
            field.set_width(width - 26., cx);
            field.set_palette(p, cx);
        });
        let input = search.read(cx).focus_handle(cx);
        let commands = &mut self.overlay.commands;
        commands.scroll.set_viewport(height - HEADER);
        let items: Vec<_> = commands
            .visible
            .iter()
            .map(|item| ListItem::new(item.name()).trailing(item.group()))
            .collect();
        let empty = items.is_empty();
        let close = Button::new("showcase:ov:command:close".into(), "关闭命令面板")
            .variant(ButtonVariant::Ghost)
            .square(true)
            .with_icon(IconSource::builtin(IconKind::Close), 14.)
            .focus(&self.bank.get("overlay.command.close", cx))
            .on_click(cx.listener(|this, _, _, cx| this.close_overlay(COMMAND, cx)))
            .into_animated_element(p, m, self.reduced)
            .absolute()
            .right(px(5.))
            .top(px(3.));
        CommandPalette::<Self>::new(
            "showcase:ov:command:panel".into(),
            search,
            items,
            commands.scroll,
            commands.selected,
            &self.bank.get("overlay.command.list", cx),
        )
        .title("命令面板")
        .size(width, height)
        .reduced_motion(self.reduced)
        .on_scroll(|this, delta, _, cx| {
            this.overlay.commands.scroll.scroll_by(delta);
            cx.notify();
        })
        .on_seek(|this, ratio, _, cx| {
            let scroll = &mut this.overlay.commands.scroll;
            scroll.scroll_to(ratio * scroll.max_offset());
            cx.notify();
        })
        .on_key(|this, event, _, cx| this.command_key(event, false, cx))
        .on_select(|this, row, _, cx| this.execute_overlay_action(COMMAND, row, cx))
        .into_element(p, m, cx)
        .on_key_down(cx.listener(move |this, event: &KeyDownEvent, w, cx| {
            if input.is_focused(w) {
                this.command_key(event, true, cx);
            }
        }))
        .child(close)
        .when(empty, |panel| {
            panel.child(
                div()
                    .absolute()
                    .top(px(107.))
                    .left(px(18.))
                    .right(px(18.))
                    .flex()
                    .justify_center()
                    .child(ui::meta(p, m, "未找到命令，试试“主题”或“材质”。")),
            )
        })
        .child(ui::meta(p, m, "↑ ↓ 选择    回车执行    Esc 关闭"))
        .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filtered_actions_keep_their_identity_and_drop_stale_selection() {
        let mut commands = Commands::new();
        commands.filter(" 暖白  LIGHT ");
        assert_eq!(commands.visible, vec![Command::Theme(true)]);
        commands.filter("材质 霜");
        assert_eq!(
            commands.visible,
            vec![Command::Finish(SurfaceMaterial::DewFrost)]
        );
        commands.filter("missing");
        assert_eq!(commands.selected, None);
        assert!(!commands.navigate("down", true));
        assert_eq!(commands.scroll.max_offset(), 0.);
        commands.filter("");
        assert_eq!(commands.selected, Some(0));
    }

    #[test]
    fn list_scrolls_to_exact_tail_and_respects_editor_keys() {
        let mut commands = Commands::new();
        assert!(!commands.navigate("end", true));
        assert!(commands.navigate("end", false));
        assert_eq!(commands.scroll.offset, commands.scroll.max_offset());
        assert!(commands.navigate("home", false));
        assert_eq!(commands.scroll.offset, 0.);
        assert!(commands.navigate("pagedown", true));
        assert!(commands.scroll.offset > 0.);
        commands.filter("dark");
        assert_eq!(commands.scroll.offset, 0.);
        assert_eq!(commands.visible, vec![Command::Theme(false)]);
    }
}
