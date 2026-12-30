//! Read from GitHub over HTTPS, only through the chosen network.

use super::Progress;
use crate::{network::Network, safety};
use anyhow::{ensure, Context, Result};
use aws_lc_rs::digest::{Context as Hasher, Digest, SHA256};
use reqwest::{redirect, Client, Response, Url};
use std::{
    fs::File, future::Future, io::Write, ops::Deref, path::Path,
    sync::atomic::Ordering::Relaxed, time::Duration,
};
use tokio::sync::watch;

/// Checksums are about a kilobyte.
const MAX_TEXT: usize = 1 << 16;
/// Far above any release.
const MAX_SIZE: u64 = 200 << 20;
const PATIENCE: Duration = Duration::from_secs(30);

pub struct Web {
    client: Client,
    network: watch::Receiver<Network>,
}

/// GitHub keeps the files on other computers of its own.
fn allowed(url: &Url) -> bool {
    let host = url.host_str().unwrap_or_default();
    url.scheme() == "https"
        && url.port().is_none()
        && (host == "github.com" || host.ends_with(".githubusercontent.com"))
}

fn follow(attempt: redirect::Attempt) -> redirect::Action {
    if attempt.previous().len() > 5 || !allowed(attempt.url()) {
        attempt.error("unexpected redirect")
    } else {
        attempt.follow()
    }
}

fn client(network: &Network) -> Result<Client> {
    let mut client = Client::builder()
        .user_agent(concat!("bear-torrent/", env!("CARGO_PKG_VERSION")))
        .https_only(cfg!(not(test)))
        .redirect(redirect::Policy::custom(follow))
        .connect_timeout(PATIENCE)
        .read_timeout(PATIENCE);
    match network {
        Network::Any => {}
        Network::Only(adapter) => {
            #[cfg(not(windows))]
            {
                client = client.interface(&adapter.name);
            }
            client = client.local_address(adapter.ip);
        }
        Network::Missing(name) => {
            let what = match name {
                None => "Your VPN".into(),
                Some(name) => format!("“{}”", safety::clean(name)),
            };
            anyhow::bail!(
                "{what} is not connected, so nothing may connect. Connect it \
                 and try again."
            );
        }
    }
    client.build().context("Could not prepare the connection.")
}

/// Its own words name addresses and are long. Say what a person can use.
async fn answer(
    request: impl Future<Output = reqwest::Result<Response>>,
) -> Result<Response> {
    let response = request.await.map_err(|error| {
        let error = error.without_url();
        crate::diagnostics::record("update", kind(&error));
        anyhow::Error::from(error)
            .context("Could not reach GitHub. Check your connection.")
    })?;
    let status = response.status();
    ensure!(
        status.is_success(),
        "GitHub answered with error {}. Try again later.",
        status.as_u16()
    );
    Ok(response)
}

fn kind(error: &reqwest::Error) -> &'static str {
    if error.is_timeout() {
        "time ran out"
    } else if error.is_connect() {
        "could not connect"
    } else if error.is_redirect() {
        "unexpected redirect"
    } else {
        "connection failed"
    }
}

/// Stop as soon as the network is no longer the one that `job` uses.
async fn while_same<T>(
    network: &mut watch::Receiver<Network>,
    job: impl Future<Output = Result<T>>,
) -> Result<T> {
    tokio::select! {
        biased;
        _ = network.changed() => {
            anyhow::bail!("The connection changed. Try again.")
        }
        result = job => result,
    }
}

async fn read(client: &Client, url: &str) -> Result<Vec<u8>> {
    let mut response = answer(client.get(url).send()).await?;
    let mut text = Vec::new();
    while let Some(part) = next(&mut response).await? {
        ensure!(
            text.len() + part.len() <= MAX_TEXT,
            "GitHub sent too much. Try again later."
        );
        text.extend_from_slice(&part);
    }
    Ok(text)
}

async fn next(
    response: &mut Response,
) -> Result<Option<impl Deref<Target = [u8]>>> {
    let part = response.chunk().await;
    part.map_err(|error| {
        crate::diagnostics::record("update", kind(&error));
        anyhow::anyhow!("The download was interrupted. Try again.")
    })
}

async fn save(
    client: &Client,
    url: &str,
    mut file: File,
    progress: &Progress,
) -> Result<Digest> {
    let mut response = answer(client.get(url).send()).await?;
    let total = response.content_length().unwrap_or(0);
    progress.total.store(total, Relaxed);
    let mut hasher = Hasher::new(&SHA256);
    let mut size = 0;
    while let Some(part) = next(&mut response).await? {
        size += part.len() as u64;
        ensure!(size <= MAX_SIZE, WRONG);
        hasher.update(&part);
        file.write_all(&part).context(UNSAVED)?;
        progress.done.store(size, Relaxed);
    }
    file.sync_all().context(UNSAVED)?;
    Ok(hasher.finish())
}

/// Say what usually helps.
pub const UNSAVED: &str =
    "Could not save the update. Check that the disk has free space.";
const WRONG: &str = "The downloaded file is not the released one, so it was \
                     not used. Try again later.";

impl Web {
    pub fn new(mut network: watch::Receiver<Network>) -> Result<Self> {
        let client = client(&network.borrow_and_update())?;
        Ok(Self { client, network })
    }

    /// Where a link leads in the end.
    pub async fn destination(&mut self, url: &str) -> Result<String> {
        let job = answer(self.client.get(url).send());
        let response = while_same(&mut self.network, job).await?;
        Ok(response.url().to_string())
    }

    pub async fn read(&mut self, url: &str) -> Result<Vec<u8>> {
        while_same(&mut self.network, read(&self.client, url)).await
    }

    /// Leaves no file behind unless it is exactly the released one.
    pub async fn save(
        &mut self,
        url: &str,
        hash: &[u8; 32],
        path: &Path,
        progress: &Progress,
    ) -> Result<()> {
        let file = File::create_new(path);
        let file = file.context(UNSAVED)?;
        let job = save(&self.client, url, file, progress);
        let result = while_same(&mut self.network, job).await;
        let result = result.and_then(|found| {
            ensure!(found.as_ref() == hash, WRONG);
            Ok(())
        });
        if result.is_err() {
            let _ = std::fs::remove_file(path);
        }
        result
    }
}

#[cfg(test)]
mod tests;
