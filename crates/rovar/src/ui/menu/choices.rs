use crate::app::{App, WorkspaceShortcut};
use anyhow::Result;
use solor::{
    Context, Div, Rgba, ScrollHandle, Signal, Styled,
    keyboard::Key,
    layout::{Origin, Size},
    px,
    semantics::Role,
    style::Property,
};
use std::rc::Rc;

type Activate = Rc<dyn Fn(&mut Context<'_>) -> Result<()>>;

struct Choice {
    top: f32,
    disabled: Property<bool>,
    activate: Activate,
}

/// Keyboard and pointer selection for the editor's custom popup rows.
pub(crate) struct Choices {
    app: App,
    active: Signal<Option<usize>>,
    items: Vec<Choice>,
    highlight: Rgba,
    height: f32,
    top: f32,
}

impl Choices {
    pub fn new(app: App, cx: &mut Context<'_>, height: f32, initial: Option<usize>) -> Self {
        let height = if app.home.mobile() {
            height.max(44.)
        } else {
            height
        };
        Self {
            app,
            active: cx.signal(initial),
            items: Vec::new(),
            highlight: app.colors.hover,
            height,
            top: 0.,
        }
    }

    pub fn highlight(mut self, color: Rgba) -> Self {
        self.highlight = color;
        self
    }

    pub fn separator(&mut self, line: Div) -> Div {
        self.top += 11.;
        line.h(px(1.)).my(px(5.)).flex_shrink(0.)
    }

    pub fn header(&mut self, row: Div) -> Div {
        self.top += 20.;
        row.h(px(20.)).flex_shrink(0.)
    }

    pub fn item(
        &mut self,
        row: Div,
        disabled: impl Into<Property<bool>>,
        select: impl Fn(&mut Context<'_>) -> Result<()> + 'static,
    ) -> Div {
        let app = self.app;
        let active = self.active;
        let index = self.items.len();
        let disabled = disabled.into();
        let activate: Activate = Rc::new(move |cx| {
            cx.set(app.menu, None)?;
            cx.focus(app.focus)?;
            select(cx)
        });
        self.items.push(Choice {
            top: self.top,
            disabled: disabled.clone(),
            activate: activate.clone(),
        });
        self.top += self.height;
        let highlight = self.highlight;
        row.h(px(self.height))
            .flex_shrink(0.)
            .role(Role::MenuItem)
            .disabled(disabled)
            // Revealing a row scrolls other rows under a stationary pointer.
            .on_pointer_move(move |_, cx| {
                if *cx.read(active)? != Some(index) {
                    cx.set(active, Some(index))?;
                }
                Ok(())
            })
            .bind_style(active, false, move |&i, style| {
                style.when(i == Some(index), |style| style.bg(highlight))
            })
            .on_click(move |cx| activate(cx))
    }

    fn navigate(
        &self,
        key: &Key,
        active: Option<usize>,
        cx: &mut Context<'_>,
    ) -> Result<Option<f32>> {
        let count = self.items.len();
        let previous = matches!(*key, Key::ArrowUp | Key::End);
        let mut next = match *key {
            Key::Home | Key::End => None,
            _ => active,
        };
        for _ in 0..count {
            let index = if previous {
                next.and_then(|i| i.checked_sub(1)).unwrap_or(count - 1)
            } else {
                next.map_or(0, |i| (i + 1) % count)
            };
            let item = &self.items[index];
            if !item.disabled.read_in(cx)? {
                cx.set(self.active, Some(index))?;
                return Ok(Some(if index == 0 { 0. } else { item.top }));
            }
            next = Some(index);
        }
        Ok(None)
    }

    pub fn bind(self, popup: Div, padding_y: f32) -> Div {
        let scroll = ScrollHandle::new();
        popup
            .py(px(padding_y))
            .role(Role::Menu)
            .focusable()
            .auto_focus()
            .track_scroll(&scroll)
            .on_key_down(move |event, cx| {
                if WorkspaceShortcut::from_key(event).is_some() {
                    return Ok(());
                }
                let active = *cx.read(self.active)?;
                match event.key {
                    Key::ArrowDown | Key::ArrowUp | Key::Home | Key::End => {
                        if let Some(top) = self.navigate(&event.key, active, cx)? {
                            scroll.scroll_to_reveal(
                                Origin {
                                    x: px(0.),
                                    y: px(top),
                                },
                                Size {
                                    width: px(1.),
                                    height: px(self.height + 2. * padding_y),
                                },
                            )?;
                        }
                    }
                    Key::Enter | Key::Space => {
                        if let Some(item) = active.and_then(|i| self.items.get(i))
                            && !item.disabled.read_in(cx)?
                        {
                            (item.activate)(cx)?;
                        }
                    }
                    Key::Escape | Key::Tab => {
                        cx.set(self.app.menu, None)?;
                        cx.focus(self.app.focus)?;
                    }
                    _ => {}
                }
                cx.prevent_default();
                Ok(())
            })
    }
}
