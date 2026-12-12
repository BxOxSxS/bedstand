use crate::backend::app_state::global_app_state;
use crate::ui::common::theme::{line_height, text_size};
use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::{self, Tree, Widget};
use iced::advanced::{Clipboard, Shell};
use iced::advanced::{Renderer, renderer};
use iced::time::Instant;
use iced::widget::text;
use iced::{
    Background, Border, Color, Element, Event, Length, Padding, Rectangle, Shadow, Size, Theme,
    mouse, touch, window,
};

pub fn flash_button<'a, Message: Clone + 'a>(
    label: impl text::IntoFragment<'a>,
) -> FlashButton<'a, Message> {
    let content = text(label)
        .size(text_size())
        .line_height(line_height())
        .width(Length::Fill)
        .center();

    FlashButton::new(content)
}

pub struct FlashButton<'a, Message> {
    content: Element<'a, Message>,
    on_release: Option<Message>,
    width: Length,
    height: Length,
    padding: Padding,
    border: bool,
}

impl<'a, Message> FlashButton<'a, Message> {
    pub fn new(content: impl Into<Element<'a, Message>>) -> Self {
        Self {
            content: content.into(),
            on_release: None,
            width: Length::Fill,
            height: Length::Shrink,
            padding: Padding::ZERO,
            border: true,
        }
    }

    pub fn on_release(mut self, message: Message) -> Self {
        self.on_release = Some(message);
        self
    }

    pub fn border(mut self, enabled: bool) -> Self {
        self.border = enabled;
        self
    }

    pub fn width(mut self, width: impl Into<Length>) -> Self {
        self.width = width.into();
        self
    }

    pub fn height(mut self, height: impl Into<Length>) -> Self {
        self.height = height.into();
        self
    }

    pub fn padding(mut self, padding: impl Into<Padding>) -> Self {
        self.padding = padding.into();
        self
    }
}

#[derive(Default)]
struct State {
    flash_until: Option<Instant>,
}

impl<Message: Clone> Widget<Message, Theme, iced::Renderer> for FlashButton<'_, Message> {
    fn size(&self) -> Size<Length> {
        Size::new(self.width, self.height)
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let padding = if self.border {
            Padding {
                top: self.padding.top + 1.0,
                right: self.padding.right + 1.0,
                bottom: self.padding.bottom + 1.0,
                left: self.padding.left + 1.0,
            }
        } else {
            self.padding
        };

        layout::padded(limits, self.width, self.height, padding, |limits| {
            self.content
                .as_widget_mut()
                .layout(&mut tree.children[0], renderer, limits)
        })
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut iced::Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let state = tree.state.downcast_ref::<State>();
        let bounds = layout.bounds();

        let (color, border_alpha, flash_alpha) = {
            let config = global_app_state().config.blocking_read();
            let a = &config.appearance;
            (a.color, a.button_border_alpha, a.button_flash_alpha)
        };
        let ui_alpha = global_app_state().runtime.ui_alpha.get();

        if self.border {
            let border_color = Color {
                a: (ui_alpha * border_alpha).clamp(0.0, 1.0),
                ..color
            };

            if border_color.a > 0.0 {
                renderer.fill_quad(
                    renderer::Quad {
                        bounds,
                        border: Border {
                            color: border_color,
                            width: 1.0,
                            radius: 0.0.into(),
                        },
                        shadow: Shadow::default(),
                        snap: true,
                    },
                    Background::Color(Color::TRANSPARENT),
                );
            }
        }

        if state.flash_until.is_some() {
            let flash_color = Color {
                a: (ui_alpha * flash_alpha).clamp(0.0, 1.0),
                ..color
            };

            if flash_color.a > 0.0 {
                let fill_bounds = if self.border {
                    Rectangle {
                        x: bounds.x + 1.0,
                        y: bounds.y + 1.0,
                        width: (bounds.width - 2.0).max(0.0),
                        height: (bounds.height - 2.0).max(0.0),
                    }
                } else {
                    bounds
                };

                renderer.fill_quad(
                    renderer::Quad {
                        bounds: fill_bounds,
                        border: Border::default(),
                        shadow: Shadow::default(),
                        snap: true,
                    },
                    Background::Color(flash_color),
                );
            }
        }

        self.content.as_widget().draw(
            &tree.children[0],
            renderer,
            theme,
            style,
            layout.children().next().unwrap(),
            cursor,
            viewport,
        );
    }

    fn tag(&self) -> widget::tree::Tag {
        widget::tree::Tag::of::<State>()
    }

    fn state(&self) -> widget::tree::State {
        widget::tree::State::new(State::default())
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.content));
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &iced::Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        self.content.as_widget_mut().update(
            &mut tree.children[0],
            event,
            layout.children().next().unwrap(),
            cursor,
            renderer,
            clipboard,
            shell,
            viewport,
        );

        if shell.is_event_captured() {
            return;
        }

        let state = tree.state.downcast_mut::<State>();
        let bounds = layout.bounds();

        match event {
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left))
            | Event::Touch(touch::Event::FingerLifted { .. }) => {
                let over = match event {
                    Event::Touch(touch::Event::FingerLifted { position, .. }) => {
                        bounds.contains(*position)
                    }
                    _ => cursor.is_over(bounds),
                };

                if over && let Some(message) = &self.on_release {
                    shell.publish(message.clone());
                    shell.capture_event();

                    let duration = global_app_state()
                        .config
                        .blocking_read()
                        .appearance
                        .button_flash_duration;

                    if !duration.is_zero() {
                        state.flash_until = Some(Instant::now() + duration);
                        shell.request_redraw();
                    }
                }
            }
            Event::Window(window::Event::RedrawRequested(now)) => {
                if let Some(until) = state.flash_until {
                    if *now >= until {
                        state.flash_until = None;
                    } else {
                        shell.request_redraw_at(until);
                    }
                }
            }
            _ => {}
        }
    }
}

impl<'a, Message: Clone + 'a> From<FlashButton<'a, Message>> for Element<'a, Message> {
    fn from(button: FlashButton<'a, Message>) -> Self {
        Self::new(button)
    }
}
