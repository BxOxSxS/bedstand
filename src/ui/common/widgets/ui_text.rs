use crate::ui::common::theme::{line_height, text_size};
use iced::widget::{Text, text};

pub fn ui_text<'a>(content: impl text::IntoFragment<'a>) -> Text<'a> {
    text(content).size(text_size()).line_height(line_height())
}
