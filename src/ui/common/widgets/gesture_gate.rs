use iced::{
    Element, Event, Length, Rectangle, Size, Theme, Vector,
    advanced::{
        Clipboard, Layout, Shell, Widget, layout, mouse, overlay, renderer,
        widget::{Operation, Tree},
    },
};
use std::{cell::Cell, rc::Rc};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GateMode {
    Forward,
    Pass,
    Begin,
    Buffer,
    Discard,
    Replay,
}

pub struct GestureGate<'a, Message>
where
    Message: 'a,
{
    content: Element<'a, Message>,
    mode: Rc<Cell<GateMode>>,
}

impl<'a, Message> GestureGate<'a, Message>
where
    Message: 'a,
{
    pub fn new(content: impl Into<Element<'a, Message>>, mode: Rc<Cell<GateMode>>) -> Self {
        Self {
            content: content.into(),
            mode,
        }
    }
}

struct BufferedEvent {
    event: Event,
    cursor: mouse::Cursor,
    viewport: Rectangle,
}

#[derive(Default)]
struct GateState {
    buffered: Vec<BufferedEvent>,
}

impl<Message> Widget<Message, Theme, iced::Renderer> for GestureGate<'_, Message>
where
    Message: 'static,
{
    fn size(&self) -> Size<Length> {
        self.content.as_widget().size()
    }

    fn size_hint(&self) -> Size<Length> {
        self.content.as_widget().size_hint()
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        self.content
            .as_widget_mut()
            .layout(&mut tree.children[0], renderer, limits)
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
        self.content.as_widget().draw(
            &tree.children[0],
            renderer,
            theme,
            style,
            layout,
            cursor,
            viewport,
        );
    }

    fn tag(&self) -> iced::advanced::widget::tree::Tag {
        iced::advanced::widget::tree::Tag::of::<GateState>()
    }

    fn state(&self) -> iced::advanced::widget::tree::State {
        iced::advanced::widget::tree::State::new(GateState::default())
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(self.content.as_widget())]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(&[self.content.as_widget()]);
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        operation: &mut dyn Operation,
    ) {
        self.content
            .as_widget_mut()
            .operate(&mut tree.children[0], layout, renderer, operation);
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
        match self.mode.get() {
            GateMode::Forward => {
                tree.state.downcast_mut::<GateState>().buffered.clear();

                self.content.as_widget_mut().update(
                    &mut tree.children[0],
                    event,
                    layout,
                    cursor,
                    renderer,
                    clipboard,
                    shell,
                    viewport,
                );
            }
            GateMode::Pass => {
                self.content.as_widget_mut().update(
                    &mut tree.children[0],
                    event,
                    layout,
                    cursor,
                    renderer,
                    clipboard,
                    shell,
                    viewport,
                );
            }
            GateMode::Begin => {
                let state = tree.state.downcast_mut::<GateState>();
                state.buffered.clear();

                state.buffered.push(BufferedEvent {
                    event: event.clone(),
                    cursor,
                    viewport: *viewport,
                });
            }
            GateMode::Buffer => {
                let state = tree.state.downcast_mut::<GateState>();

                state.buffered.push(BufferedEvent {
                    event: event.clone(),
                    cursor,
                    viewport: *viewport,
                });
            }
            GateMode::Discard => {
                tree.state.downcast_mut::<GateState>().buffered.clear();
            }
            GateMode::Replay => {
                let buffered = {
                    let state = tree.state.downcast_mut::<GateState>();

                    std::mem::take(&mut state.buffered)
                };

                for buffered_event in buffered {
                    self.content.as_widget_mut().update(
                        &mut tree.children[0],
                        &buffered_event.event,
                        layout,
                        buffered_event.cursor,
                        renderer,
                        clipboard,
                        shell,
                        &buffered_event.viewport,
                    );
                }

                self.content.as_widget_mut().update(
                    &mut tree.children[0],
                    event,
                    layout,
                    cursor,
                    renderer,
                    clipboard,
                    shell,
                    viewport,
                );
            }
        }
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &iced::Renderer,
    ) -> mouse::Interaction {
        self.content.as_widget().mouse_interaction(
            &tree.children[0],
            layout,
            cursor,
            viewport,
            renderer,
        )
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &iced::Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, iced::Renderer>> {
        self.content.as_widget_mut().overlay(
            &mut tree.children[0],
            layout,
            renderer,
            viewport,
            translation,
        )
    }
}
