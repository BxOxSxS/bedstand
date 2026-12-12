use crate::backend::app_state::config::{LedCommand, LedConfig};
use crate::backend::app_state::global_app_state;
use crate::backend::app_state::state::{Setter, State};
use crate::error::*;
use rustuya::tokio::{Device, Event};
use std::str::from_utf8;
use std::sync::Arc;
use tracing::{debug, error};

#[derive(Debug, Clone)]
pub struct Led {
    pub power: State<bool>,
    dev: Device,
}

impl Led {
    pub fn new(config: LedConfig) -> Result<Self> {
        let version = rustuya::tokio::Version::parse(&config.version)
            .ok_or_else(|| Error::new("cannot parse rustuya version"))?;

        let dev = Device::builder(config.id.clone(), config.local_key.clone())
            .address(config.ip.clone())
            .version(version)
            .connect()?;
        let dev_clone = dev.clone();

        let power = State::new(false);
        let setter: Setter<bool> = Arc::new(move |value| {
            let dev_clone = dev_clone.clone();
            Box::pin(async move {
                let dp = global_app_state().config.read().await.led.power_dp;
                match dev_clone.set_value(dp, value).await {
                    Ok(_) => Ok(false),
                    Err(e) => {
                        let _ = Error::from(e);
                        Err(Error::new("Failed to set LED power state"))
                    }
                }
            })
        });
        let power = power.with_setter(setter);

        Self::on_connect(dev.clone(), config.on_connect.clone());
        Self::power(dev.clone(), config.power_dp, power.clone());

        Ok(Led { power, dev })
    }

    fn on_connect(dev: Device, on_connect: Vec<LedCommand>) {
        tokio::spawn(async move {
            let mut watch = dev.watch_connected();
            while let Ok(()) = watch.changed().await {
                let connect = *watch.borrow();
                debug!("LED device connection state changed: {}", connect);
                if connect {
                    for command in &on_connect {
                        if let Err(e) = dev.set_value(command.dp, command.value.clone()).await {
                            let _ = Error::from(e);
                        }
                    }
                }
            }
        });
    }
    fn power(dev: Device, power_dp: u32, power_state: State<bool>) {
        tokio::spawn(async move {
            let mut events = dev.listener();
            while let Some(event) = events.recv().await {
                let Event::Frame(message) = event else {
                    continue;
                };

                let Ok(value) = serde_json::from_slice::<serde_json::Value>(&message.payload)
                else {
                    error!("Failed to parse message payload: {:?}", message.payload);
                    from_utf8(&message.payload)
                        .map(|s| error!("payload as string: {}", s))
                        .ok();
                    continue;
                };

                let Some(power) = value
                    .get("dps")
                    .and_then(|dps| dps.get(power_dp.to_string()))
                    .and_then(serde_json::Value::as_bool)
                else {
                    continue;
                };

                power_state.publish(power);
            }
        });
    }

    #[allow(dead_code)]
    pub async fn query(&self) -> Result<()> {
        match self.dev.query().await {
            Ok(_) => Ok(()),
            Err(e) => Err(Error::from(e)),
        }
    }
    pub fn query_detached(&self) {
        let dev = self.dev.clone();
        tokio::spawn(async move {
            if let Err(e) = dev.query().await {
                let _ = Error::from(e);
            }
        });
    }

    pub async fn run(&self, command: LedCommand) -> Result<()> {
        match self.dev.set_value(command.dp, command.value).await {
            Ok(_) => Ok(()),
            Err(e) => Err(Error::from(e)),
        }
    }
    pub fn run_detached(&self, command: LedCommand) {
        let dev = self.dev.clone();
        tokio::spawn(async move {
            if let Err(e) = dev.set_value(command.dp, command.value).await {
                let _ = Error::from(e);
            }
        });
    }

    pub async fn reconnect(&self) {
        debug!("Reconnecting to LED device");
        self.dev.connect_now().await;
        let on_connect = &global_app_state().config.read().await.led.on_connect;
        for command in on_connect {
            if let Err(e) = self.dev.set_value(command.dp, command.value.clone()).await {
                let _ = Error::from(e);
            }
        }
    }
    pub fn reconnect_detached(&self) {
        let self_clone = self.clone();
        tokio::spawn(async move {
            self_clone.reconnect().await;
        });
    }
}
