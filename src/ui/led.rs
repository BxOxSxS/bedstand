use crate::backend::app_state::global_app_state;
use crate::error::*;
use crate::ui::common::widgets::flash_button::flash_button;
use crate::ui::common::widgets::grid::{grid, grid_column, grid_row};
use chrono::{DateTime, Duration, Local};
use iced::{Element, Subscription};
use tracing::{debug, warn};

const LED_TOGGLE_LIMIT: Duration = Duration::milliseconds(500);

#[derive(Debug, Clone)]
pub enum LedMessage {
    PowerToggle,
    SetCommand(usize),
    PollPower,
    PowerPolled(bool),
    Reconnect,
}

pub struct Led {
    power: bool,
    last_toggle: DateTime<Local>,
}

impl Led {
    pub fn new() -> Result<Self> {
        let hardware = global_app_state().hardware.blocking_read();
        if let Some(led) = hardware.led.as_ref() {
            Ok(Self {
                power: led.power.get(),
                last_toggle: Local::now(),
            })
        } else {
            Err(Error::new("LED hardware not initialized"))
        }
    }

    pub fn update(&mut self, message: LedMessage) {
        match message {
            LedMessage::PowerToggle => {
                if self.last_toggle + LED_TOGGLE_LIMIT > Local::now() {
                    warn!("Ignoring rapid LED toggle");
                    return;
                }
                self.last_toggle = Local::now();

                let hardware = global_app_state().hardware.blocking_read();

                if let Some(led) = hardware.led.as_ref() {
                    let power_state = &led.power;
                    let power = power_state.get();
                    power_state.set_detached(!power);
                }
            }
            LedMessage::SetCommand(command) => {
                let command =
                    global_app_state().config.blocking_read().led.commands[command].clone();
                let hardware = global_app_state().hardware.blocking_read();

                if let Some(led) = hardware.led.as_ref() {
                    debug!("Running LED command: {}", command.name);
                    for c in command.commands {
                        led.run_detached(c);
                    }
                }
            }
            LedMessage::PollPower => {
                let hardware = global_app_state().hardware.blocking_read();

                if let Some(led) = hardware.led.as_ref() {
                    led.query_detached();
                }
            }
            LedMessage::PowerPolled(p) => {
                self.power = p;
            }
            LedMessage::Reconnect => {
                let hardware = global_app_state().hardware.blocking_read();

                if let Some(led) = hardware.led.as_ref() {
                    led.reconnect_detached();
                }
            }
        }
    }

    pub fn subscription(&self) -> Subscription<LedMessage> {
        let pool = crate::ui::common::timing::aligned_every(
            global_app_state()
                .config
                .blocking_read()
                .led
                .power_pool_interval,
        )
        .map(|_| LedMessage::PollPower);
        let power = if let Some(led) = global_app_state().hardware.blocking_read().led.as_ref() {
            led.power.subscription(LedMessage::PowerPolled)
        } else {
            Subscription::none()
        };
        Subscription::batch([pool, power])
    }

    pub fn view(&self) -> Element<'_, LedMessage> {
        let (commands, turn_on, turn_off, reconnect) = {
            let config = global_app_state().config.blocking_read();
            (
                config.led.commands.clone(),
                config.translation.turn_on.clone(),
                config.translation.turn_off.clone(),
                config.translation.reconnect.clone(),
            )
        };

        let power_text = if self.power { turn_off } else { turn_on };

        let top_row = grid_row([
            flash_button(power_text)
                .border(false)
                .on_release(LedMessage::PowerToggle)
                .into(),
            flash_button(reconnect)
                .border(false)
                .on_release(LedMessage::Reconnect)
                .into(),
        ]);

        let command_rows = commands.chunks(3).enumerate().map(|(row_index, chunk)| {
            grid_row(chunk.iter().enumerate().map(|(column_index, command)| {
                flash_button(command.name.clone())
                    .border(false)
                    .on_release(LedMessage::SetCommand(row_index * 3 + column_index))
                    .into()
            }))
        });

        grid(
            grid_column(std::iter::once(top_row).chain(command_rows)),
            false,
        )
    }
}
