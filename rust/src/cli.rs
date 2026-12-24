//! Interface en ligne de commande NOVA : gestion des comptes (remplace app.cli Python).
use crate::auth::{hash_password, validate_password_strength, revoke_all_user_sessions, ROLES};
use crate::config::Settings;
use crate::db::{init_db, now_db, Db};
use rusqlite::{params, Connection, OptionalExtension};
use std::io::IsTerminal;
use std::sync::LazyLock;

static USERNAME_RE: LazyLock<regex::Regex> = LazyLock::new(|| regex::Regex::new(r"^[A-Za-z0-9_.-]{3,32}$").unwrap());

fn usage() {
    println!("NOVA Server Manager - CLI (Rust)");
    println!("Usage : nova-server <commande> [options]");
    println!("  create-admin [--username admin] [--password-env NOVA_ADMIN_PASSWORD] [--update] [--role admin]");
    println!("  create-user --username <nom> [--role viewer] [--password-env NOVA_USER_PASSWORD] [--update]");
    println!("  set-password --username <nom> [--password-env NOVA_NEW_PASSWORD]");
    println!("  list-users");
    println!("Sans commande : démarre le serveur NOVA.");
}

fn arg_value(args: &[String], flag: &str) -> Option<String> {
    args.iter().position(|a| a == flag).and_then(|i| args.get(i + 1)).cloned()
}

fn has_flag(args: &[String], flag: &str) -> bool {
    args.iter().any(|a| a == flag)
}

fn read_password(env_name: &str) -> Result<String, i32> {
    if let Ok(value) = std::env::var(env_name) {
        if !value.is_empty() {
            return Ok(value);
        }
    }
    if !std::io::stdin().is_terminal() {
        eprintln!("Erreur : définissez {env_name} ou utilisez un terminal interactif.");
        return Err(2);
    }
    let first = rpassword::prompt_password("Mot de passe : ").map_err(|_| 2)?;
    let second = rpassword::prompt_password("Confirmez le mot de passe : ").map_err(|_| 2)?;
    if first != second {
        eprintln!("Erreur : les mots de passe ne correspondent pas.");
        return Err(2);
    }
    Ok(first)
}

fn create_user(conn: &Connection, username: &str, password: &str, role: &str, update: bool) -> i32 {
    if !USERNAME_RE.is_match(username) {
        eprintln!("Erreur : nom d'utilisateur invalide (3 à 32 caractères : lettres, chiffres, . _ -).");
        return 2;
    }
    if !ROLES.contains(&role) {
        eprintln!("Erreur : rôle invalide (admin, operator ou viewer).");
        return 2;
    }
    let issues = validate_password_strength(password, Some(username));
    if !issues.is_empty() {
        eprintln!("Erreur : {}", issues.join(" "));
        return 2;
    }
    let existing: Option<i64> = conn
        .query_row("SELECT id FROM users WHERE username = ?1", params![username], |r| r.get(0))
        .optional()
        .unwrap_or(None);
    if existing.is_some() && !update {
        eprintln!("Erreur : l'utilisateur '{username}' existe déjà (utilisez --update).");
        return 1;
    }
    let hash = hash_password(password);
    let now = now_db();
    match existing {
        None => {
            if let Err(err) = conn.execute(
                "INSERT INTO users (username, password_hash, role, is_active, created_at, updated_at, last_login_at)
                 VALUES (?1, ?2, ?3, 1, ?4, ?4, NULL)",
                params![username, hash, role, now],
            ) {
                eprintln!("Erreur : {err}");
                return 1;
            }
            println!("Utilisateur '{username}' créé avec le rôle {role}.");
        }
        Some(id) => {
            let result = if update {
                conn.execute(
                    "UPDATE users SET password_hash = ?1, role = ?2, is_active = 1, updated_at = ?3 WHERE id = ?4",
                    params![hash, role, now, id],
                )
            } else {
                conn.execute(
                    "UPDATE users SET password_hash = ?1, updated_at = ?2 WHERE id = ?3",
                    params![hash, now, id],
                )
            };
            if let Err(err) = result {
                eprintln!("Erreur : {err}");
                return 1;
            }
            println!("Utilisateur '{username}' mis à jour (rôle {role}).");
        }
    }
    0
}

fn set_password(conn: &Connection, username: &str, password: &str) -> i32 {
    let issues = validate_password_strength(password, Some(username));
    if !issues.is_empty() {
        eprintln!("Erreur : {}", issues.join(" "));
        return 2;
    }
    let existing: Option<i64> = conn
        .query_row("SELECT id FROM users WHERE username = ?1", params![username], |r| r.get(0))
        .optional()
        .unwrap_or(None);
    let Some(id) = existing else {
        eprintln!("Erreur : utilisateur '{username}' introuvable.");
        return 1;
    };
    let hash = hash_password(password);
    if let Err(err) = conn.execute(
        "UPDATE users SET password_hash = ?1, updated_at = ?2 WHERE id = ?3",
        params![hash, now_db(), id],
    ) {
        eprintln!("Erreur : {err}");
        return 1;
    }
    let count = revoke_all_user_sessions(conn, id, None).unwrap_or(0);
    println!("Mot de passe de '{username}' modifié. {count} session(s) révoquée(s).");
    0
}

fn list_users(conn: &Connection) -> i32 {
    let mut stmt = match conn.prepare("SELECT username, role, is_active, last_login_at FROM users ORDER BY username") {
        Ok(s) => s,
        Err(err) => {
            eprintln!("Erreur : {err}");
            return 1;
        }
    };
    let rows = match stmt.query_map([], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, i64>(2)?,
            row.get::<_, Option<String>>(3)?,
        ))
    }) {
        Ok(r) => r,
        Err(err) => {
            eprintln!("Erreur : {err}");
            return 1;
        }
    };
    let mut any = false;
    for row in rows.flatten() {
        any = true;
        let (username, role, is_active, last_login_at) = row;
        let state = if is_active != 0 { "actif" } else { "désactivé" };
        let last = last_login_at.map(|l| crate::db::iso_owned_from_db(&l)).unwrap_or_else(|| "jamais".into());
        println!("{username}\t{role}\t{state}\tdernière connexion : {last}");
    }
    if !any {
        println!("Aucun utilisateur.");
    }
    0
}

/// Point d'entrée CLI ; retourne le code de sortie.
pub fn run(args: &[String]) -> i32 {
    // Aide et version : aucune base de données ni configuration nécessaire.
    match args.first().map(|s| s.as_str()) {
        Some("--version") | Some("-V") => {
            println!("nova-server {}", crate::error::APP_VERSION);
            return 0;
        }
        Some("help") | Some("--help") | Some("-h") => {
            usage();
            return 0;
        }
        _ => {}
    }
    let settings = Settings::from_env();
    let db = Db::new(settings.db_path());
    if let Err(err) = init_db(&db) {
        eprintln!("Erreur base de données : {err}");
        return 1;
    }
    let conn = match db.connect() {
        Ok(c) => c,
        Err(err) => {
            eprintln!("Erreur base de données : {err}");
            return 1;
        }
    };
    let command = args.first().map(|s| s.as_str()).unwrap_or("");
    match command {
        "create-admin" => {
            let username = arg_value(args, "--username").unwrap_or_else(|| settings.admin_username.clone());
            let role = arg_value(args, "--role").unwrap_or_else(|| "admin".to_string());
            let env_name = arg_value(args, "--password-env").unwrap_or_else(|| "NOVA_ADMIN_PASSWORD".into());
            match read_password(&env_name) {
                Ok(password) => create_user(&conn, &username, &password, &role, has_flag(args, "--update")),
                Err(code) => code,
            }
        }
        "create-user" => {
            let Some(username) = arg_value(args, "--username") else {
                eprintln!("Erreur : --username est requis.");
                return 2;
            };
            let role = arg_value(args, "--role").unwrap_or_else(|| "viewer".to_string());
            let env_name = arg_value(args, "--password-env").unwrap_or_else(|| "NOVA_USER_PASSWORD".into());
            match read_password(&env_name) {
                Ok(password) => create_user(&conn, &username, &password, &role, has_flag(args, "--update")),
                Err(code) => code,
            }
        }
        "set-password" => {
            let Some(username) = arg_value(args, "--username") else {
                eprintln!("Erreur : --username est requis.");
                return 2;
            };
            let env_name = arg_value(args, "--password-env").unwrap_or_else(|| "NOVA_NEW_PASSWORD".into());
            match read_password(&env_name) {
                Ok(password) => set_password(&conn, &username, &password),
                Err(code) => code,
            }
        }
        "list-users" => list_users(&conn),
        other => {
            eprintln!("Commande inconnue : {other}");
            usage();
            2
        }
    }
}
