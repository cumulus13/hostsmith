use std::path::PathBuf;

use actix_web::middleware::DefaultHeaders;
use actix_web::{web, App, HttpServer};
use clap::{Parser, Subcommand};
use clap_color_help::default_styles;
use clap_version_flag::colorful_version;
use hostsmith_core::api::Role;
use hostsmith_core::platform;
use hostsmith_server::{auth, bootstrap_admin, configure, db, AppState, Config};

/// Hostsmith server - web UI and REST API for your hosts file.
#[derive(Parser)]
#[command(name = "hostsmithd", version, about, styles=default_styles())]
struct Cli {
    /// Hosts file to manage (default: the platform's hosts file).
    #[arg(long, env = "HOSTSMITH_HOSTS_FILE", global = true)]
    hosts_file: Option<PathBuf>,

    /// Directory for the database (users, sessions, history).
    #[arg(
        long,
        env = "HOSTSMITH_DATA_DIR",
        default_value = "hostsmith-data",
        global = true
    )]
    data_dir: PathBuf,

    /// Address to listen on.
    #[arg(long, env = "HOSTSMITH_BIND", default_value = "127.0.0.1:8787")]
    bind: String,

    /// Lifetime of web sessions in hours.
    #[arg(long, env = "HOSTSMITH_SESSION_HOURS", default_value_t = 24)]
    session_hours: i64,

    /// Mark the session cookie `Secure` (use when served over HTTPS).
    #[arg(long, env = "HOSTSMITH_SECURE_COOKIES")]
    secure_cookies: bool,

    /// Number of history snapshots to keep.
    #[arg(long, env = "HOSTSMITH_MAX_HISTORY", default_value_t = 500)]
    max_history: usize,

    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand)]
enum Command {
    /// Run the server (default).
    Serve,
    /// Manage users without a running server.
    #[command(subcommand)]
    User(UserCmd),
}

#[derive(Subcommand)]
enum UserCmd {
    /// List users.
    List,
    /// Create a user.
    Add {
        username: String,
        #[arg(long, default_value = "editor")]
        role: String,
        /// Password (prompted when omitted).
        #[arg(long, env = "HOSTSMITH_PASSWORD")]
        password: Option<String>,
    },
    /// Set a new password for a user.
    Passwd {
        username: String,
        #[arg(long, env = "HOSTSMITH_PASSWORD")]
        password: Option<String>,
    },
}

fn prompt_password(given: Option<String>) -> anyhow::Result<String> {
    if let Some(p) = given {
        return Ok(p);
    }
    let a = rpassword::prompt_password("New password: ")?;
    let b = rpassword::prompt_password("Repeat password: ")?;
    anyhow::ensure!(a == b, "passwords do not match");
    Ok(a)
}

fn user_command(state: &AppState, cmd: UserCmd) -> anyhow::Result<()> {
    match cmd {
        UserCmd::List => {
            for u in db::list_users(&state.db())? {
                println!("{:<24} {:<8} created {}", u.username, u.role, u.created_at);
            }
        }
        UserCmd::Add {
            username,
            role,
            password,
        } => {
            let role = Role::parse(&role)
                .ok_or_else(|| anyhow::anyhow!("role must be admin, editor or viewer"))?;
            auth::validate_username(&username).map_err(|e| anyhow::anyhow!("{e}"))?;
            let pw = prompt_password(password)?;
            auth::validate_password(&pw).map_err(|e| anyhow::anyhow!("{e}"))?;
            let hash = auth::hash_password(&pw).map_err(anyhow::Error::msg)?;
            db::create_user(&state.db(), &username, &hash, role)?;
            println!("created user `{username}` ({role})");
        }
        UserCmd::Passwd { username, password } => {
            let user = db::user_by_name(&state.db(), &username)?
                .ok_or_else(|| anyhow::anyhow!("no such user: {username}"))?;
            let pw = prompt_password(password)?;
            auth::validate_password(&pw).map_err(|e| anyhow::anyhow!("{e}"))?;
            let hash = auth::hash_password(&pw).map_err(anyhow::Error::msg)?;
            let conn = state.db();
            db::set_password(&conn, user.id, &hash)?;
            db::delete_all_user_sessions(&conn, user.id)?;
            println!("password updated for `{username}`; existing sessions were revoked");
        }
    }
    Ok(())
}

#[actix_web::main]
async fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    if args.len() == 2 && (args[1] == "-V" || args[1] == "--version") {
        let version = colorful_version!();
        version.print_and_exit();
    }
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()),
        )
        .init();

    let cli = Cli::parse();
    let hosts_path = cli
        .hosts_file
        .clone()
        .unwrap_or_else(platform::default_hosts_path);
    let cfg = Config {
        hosts_path: hosts_path.clone(),
        db_path: cli.data_dir.join("hostsmith.db"),
        session_hours: cli.session_hours.max(1),
        secure_cookies: cli.secure_cookies,
        max_history: cli.max_history.max(10),
    };
    let state = web::Data::new(AppState::new(cfg)?);

    if let Some(Command::User(cmd)) = cli.command {
        return user_command(&state, cmd);
    }

    if let Some((user, generated)) =
        bootstrap_admin(&state, std::env::var("HOSTSMITH_ADMIN_PASSWORD").ok())?
    {
        match generated {
            Some(pass) => {
                eprintln!("\n=====================================================");
                eprintln!(" First start: administrator account created");
                eprintln!("   username: {user}");
                eprintln!("   password: {pass}");
                eprintln!(" Change it after logging in (Account page).");
                eprintln!("=====================================================\n");
            }
            None => tracing::info!("administrator account `{user}` created with the password from HOSTSMITH_ADMIN_PASSWORD"),
        }
    }

    match state.sync_history() {
        Ok(()) => {}
        Err(e) => tracing::error!("cannot read {}: {e}", hosts_path.display()),
    }
    if !platform::is_writable(&hosts_path) {
        tracing::warn!(
            "{} is not writable by this process - the UI works read-only. Run as Administrator/root to allow edits.",
            hosts_path.display()
        );
    }
    if !cli.bind.starts_with("127.")
        && !cli.bind.starts_with("localhost")
        && !cli.bind.starts_with("[::1]")
    {
        tracing::warn!(
            "listening on {} - the traffic is NOT encrypted. Put a TLS reverse proxy in front of Hostsmith.",
            cli.bind
        );
    }

    tracing::info!("managing {}", hosts_path.display());
    tracing::info!("web UI: http://{}/", cli.bind);

    HttpServer::new(move || {
        App::new()
            .app_data(state.clone())
            .wrap(
                DefaultHeaders::new()
                    .add(("X-Content-Type-Options", "nosniff"))
                    .add(("X-Frame-Options", "DENY"))
                    .add(("Referrer-Policy", "no-referrer"))
                    .add(("Cache-Control", "no-store"))
                    .add((
                        "Content-Security-Policy",
                        "default-src 'self'; img-src 'self' data:; frame-ancestors 'none'; base-uri 'none'; form-action 'self'",
                    )),
            )
            .configure(configure)
    })
    .bind(&cli.bind)?
    .run()
    .await?;
    Ok(())
}
