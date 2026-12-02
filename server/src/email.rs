//! Transactional email delivery for passwordless email sign-in (`Q-7`).
//!
//! Uses standard async SMTP (`lettre` over rustls) when `FELTPREP_SMTP_HOST` is
//! configured, falls back to a local development log transport when unset, and supports
//! an in-memory capture sink for automated integration tests.

use std::sync::{Arc, Mutex};

use lettre::message::header::ContentType;
use lettre::transport::smtp::authentication::Credentials;
use lettre::{AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor};

use crate::config::SmtpConfig;

/// Payload for one passwordless sign-in email (6-digit OTP + one-click magic link).
#[derive(Clone, Debug)]
pub struct LoginEmail {
    pub to: String,
    pub otp_code: String,
    pub magic_link: String,
    pub expires_minutes: u64,
}

#[derive(Clone)]
pub struct EmailService(Arc<Transport>);

enum Transport {
    Smtp { from: String, mailer: AsyncSmtpTransport<Tokio1Executor> },
    DevLog,
    Capture(Mutex<Vec<LoginEmail>>),
}

impl EmailService {
    /// Builds an SMTP transport when configured, or a dev console-log transport otherwise.
    pub fn from_config(smtp: Option<&SmtpConfig>) -> Result<EmailService, String> {
        match smtp {
            Some(cfg) => {
                let mut builder = AsyncSmtpTransport::<Tokio1Executor>::starttls_relay(&cfg.host)
                    .map_err(|e| format!("FELTPREP_SMTP_HOST invalid: {e}"))?
                    .port(cfg.port);
                if let (Some(u), Some(p)) = (&cfg.user, &cfg.pass) {
                    builder = builder.credentials(Credentials::new(u.clone(), p.clone()));
                }
                Ok(EmailService(Arc::new(Transport::Smtp { from: cfg.from.clone(), mailer: builder.build() })))
            }
            None => Ok(EmailService(Arc::new(Transport::DevLog))),
        }
    }

    /// Creates an in-memory capturing transport for integration tests.
    pub fn capture() -> EmailService {
        EmailService(Arc::new(Transport::Capture(Mutex::new(Vec::new()))))
    }

    /// Returns all captured emails (empty unless created with [`EmailService::capture`]).
    pub fn captured(&self) -> Vec<LoginEmail> {
        match &*self.0 {
            Transport::Capture(list) => list.lock().unwrap_or_else(|p| p.into_inner()).clone(),
            _ => Vec::new(),
        }
    }

    pub async fn send_login(&self, msg: LoginEmail) -> Result<(), String> {
        match &*self.0 {
            Transport::Smtp { from, mailer } => {
                let body = format!(
                    "Your FeltPrep sign-in code is: {code}\n\n\
                     Or open this one-click sign-in link:\n{link}\n\n\
                     This code and link expire in {mins} minutes and can only be used once.\n\
                     If you did not request this email, you can safely ignore it.\n",
                    code = msg.otp_code,
                    link = msg.magic_link,
                    mins = msg.expires_minutes,
                );
                let email = Message::builder()
                    .from(from.parse().map_err(|e| format!("invalid FELTPREP_SMTP_FROM: {e}"))?)
                    .to(msg.to.parse().map_err(|e| format!("invalid recipient address: {e}"))?)
                    .subject(format!("FeltPrep sign-in code: {}", msg.otp_code))
                    .header(ContentType::TEXT_PLAIN)
                    .body(body)
                    .map_err(|e| format!("email build failed: {e}"))?;
                mailer.send(email).await.map_err(|e| format!("smtp send failed: {e}"))?;
                Ok(())
            }
            Transport::DevLog => {
                tracing::info!(
                    recipient = %msg.to,
                    otp = %msg.otp_code,
                    magic_link = %msg.magic_link,
                    expires_minutes = msg.expires_minutes,
                    "dev email transport: login code generated (configure FELTPREP_SMTP_HOST for SMTP delivery)"
                );
                Ok(())
            }
            Transport::Capture(list) => {
                list.lock().unwrap_or_else(|p| p.into_inner()).push(msg);
                Ok(())
            }
        }
    }
}
