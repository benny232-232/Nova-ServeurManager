"""Interface en ligne de commande NOVA : gestion des comptes.

Exemples :
    python -m app.cli create-admin --username admin
    python -m app.cli set-password --username admin
    python -m app.cli list-users
"""
from __future__ import annotations

import argparse
import getpass
import os
import re
import sys

from sqlalchemy import select

from app.core.permissions import ROLES
from app.database.base import get_session_factory, init_db
from app.database.models import User
from app.security.passwords import hash_password, validate_password_strength

USERNAME_RE = re.compile(r"^[A-Za-z0-9_.-]{3,32}$")


def _read_password(env_name: str) -> str:
    value = os.environ.get(env_name)
    if value:
        return value
    if not sys.stdin.isatty():
        print(f"Erreur : définissez {env_name} ou utilisez un terminal interactif.", file=sys.stderr)
        raise SystemExit(2)
    first = getpass.getpass("Mot de passe : ")
    second = getpass.getpass("Confirmez le mot de passe : ")
    if first != second:
        print("Erreur : les mots de passe ne correspondent pas.", file=sys.stderr)
        raise SystemExit(2)
    return first


def _create_user(username: str, password: str, role: str, update: bool = False) -> int:
    if not USERNAME_RE.match(username):
        print("Erreur : nom d'utilisateur invalide (3 à 32 caractères : lettres, chiffres, . _ -).", file=sys.stderr)
        return 2
    if role not in ROLES:
        print("Erreur : rôle invalide (admin, operator ou viewer).", file=sys.stderr)
        return 2
    issues = validate_password_strength(password, username)
    if issues:
        print("Erreur : " + " ".join(issues), file=sys.stderr)
        return 2
    init_db()
    factory = get_session_factory()
    with factory() as db:
        user = db.scalar(select(User).where(User.username == username))
        if user is not None and not update:
            print(f"Erreur : l'utilisateur '{username}' existe déjà (utilisez --update).", file=sys.stderr)
            return 1
        if user is None:
            db.add(User(username=username, password_hash=hash_password(password), role=role, is_active=True))
            print(f"Utilisateur '{username}' créé avec le rôle {role}.")
        else:
            user.password_hash = hash_password(password)
            if update:
                user.role = role
                user.is_active = True
            print(f"Utilisateur '{username}' mis à jour (rôle {user.role}).")
        db.commit()
    return 0


def _set_password(username: str, password: str) -> int:
    issues = validate_password_strength(password, username)
    if issues:
        print("Erreur : " + " ".join(issues), file=sys.stderr)
        return 2
    init_db()
    factory = get_session_factory()
    with factory() as db:
        user = db.scalar(select(User).where(User.username == username))
        if user is None:
            print(f"Erreur : utilisateur '{username}' introuvable.", file=sys.stderr)
            return 1
        user.password_hash = hash_password(password)
        db.commit()
        # Révoquer toutes les sessions existantes
        from app.core.security import revoke_all_user_sessions

        count = revoke_all_user_sessions(db, user.id)
        print(f"Mot de passe de '{username}' modifié. {count} session(s) révoquée(s).")
    return 0


def _list_users() -> int:
    init_db()
    factory = get_session_factory()
    with factory() as db:
        users = db.scalars(select(User).order_by(User.username)).all()
        if not users:
            print("Aucun utilisateur.")
        for u in users:
            state = "actif" if u.is_active else "désactivé"
            last = u.last_login_at.isoformat() if u.last_login_at else "jamais"
            print(f"{u.username}\t{u.role}\t{state}\tdernière connexion : {last}")
    return 0


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(prog="nova", description="NOVA Server Manager - CLI")
    sub = parser.add_subparsers(dest="command", required=True)

    p_admin = sub.add_parser("create-admin", help="Créer un compte administrateur")
    p_admin.add_argument("--username", default="admin")
    p_admin.add_argument("--password-env", default="NOVA_ADMIN_PASSWORD")
    p_admin.add_argument("--update", action="store_true", help="Mettre à jour si le compte existe")
    p_admin.add_argument("--role", default="admin", choices=list(ROLES))

    p_user = sub.add_parser("create-user", help="Créer un compte (admin, operator, viewer)")
    p_user.add_argument("--username", required=True)
    p_user.add_argument("--role", default="viewer", choices=list(ROLES))
    p_user.add_argument("--password-env", default="NOVA_USER_PASSWORD")
    p_user.add_argument("--update", action="store_true")

    p_pwd = sub.add_parser("set-password", help="Changer le mot de passe d'un compte")
    p_pwd.add_argument("--username", required=True)
    p_pwd.add_argument("--password-env", default="NOVA_NEW_PASSWORD")

    sub.add_parser("list-users", help="Lister les comptes")

    args = parser.parse_args(argv)
    if args.command == "create-admin":
        return _create_user(args.username, _read_password(args.password_env), args.role, update=args.update)
    if args.command == "create-user":
        return _create_user(args.username, _read_password(args.password_env), args.role, update=args.update)
    if args.command == "set-password":
        return _set_password(args.username, _read_password(args.password_env))
    if args.command == "list-users":
        return _list_users()
    parser.print_help()
    return 1


if __name__ == "__main__":
    raise SystemExit(main())
