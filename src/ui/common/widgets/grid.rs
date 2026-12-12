use crate::backend::app_state::global_app_state;
use iced::widget::{Column, Row, container, rule};
use iced::{Border, Color, Element, Length};

fn border_color() -> Color {
    let (mut color, border_alpha) = {
        let config = global_app_state().config.blocking_read();
        (
            config.appearance.color,
            config.appearance.button_border_alpha,
        )
    };
    color.a = (global_app_state().runtime.ui_alpha.get() * border_alpha).clamp(0.0, 1.0);
    color
}

fn rule_style(_: &iced::Theme) -> rule::Style {
    rule::Style {
        color: border_color(),
        radius: 0.0.into(),
        fill_mode: rule::FillMode::Full,
        snap: true,
    }
}

pub fn grid_row<'a, Message: 'a>(
    items: impl IntoIterator<Item = Element<'a, Message>>,
) -> Element<'a, Message> {
    let mut row = Row::new()
        .spacing(0)
        .width(Length::Fill)
        .height(Length::Shrink);

    for (i, item) in items.into_iter().enumerate() {
        if i > 0 {
            row = row.push(rule::vertical(1).style(rule_style));
        }
        row = row.push(item);
    }

    row.into()
}

pub fn grid_column<'a, Message: 'a>(
    items: impl IntoIterator<Item = Element<'a, Message>>,
) -> Element<'a, Message> {
    let mut col = Column::new()
        .spacing(0)
        .width(Length::Fill)
        .height(Length::Shrink);

    for (i, item) in items.into_iter().enumerate() {
        if i > 0 {
            col = col.push(rule::horizontal(1).style(rule_style));
        }
        col = col.push(item);
    }

    col.into()
}

pub fn grid<'a, Message: 'a>(
    content: impl Into<Element<'a, Message>>,
    outer_border: bool,
) -> Element<'a, Message> {
    if !outer_border {
        return content.into();
    }

    container(content)
        .width(Length::Fill)
        .height(Length::Shrink)
        .padding(1)
        .style(|_| container::Style {
            border: Border {
                color: border_color(),
                width: 1.0,
                radius: 0.0.into(),
            },
            ..Default::default()
        })
        .into()
}
