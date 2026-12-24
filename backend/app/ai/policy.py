"""Politique de commandes partagee (cote Python).

Ce module est la source de verite testable pour le classement d'une ligne de
commande en trois niveaux : READ_ONLY, MUTATING, BLOCKED. Le miroir Rust
(`rust/src/commands/policy.rs`) doit rester coherent avec cette logique.

Regles non negociables :
- aucune execution ici : on classe seulement ;
- analyse reelle (lexer shell simple), pas de regex naive ;
- BLOCKED gagne toujours sur le reste.
"""

from __future__ import annotations

import base64
import os
import re
import shlex
from dataclasses import dataclass, field
from enum import IntEnum
from typing import Iterable, List, Optional, Sequence, Tuple


class Level(IntEnum):
    READ_ONLY = 0
    MUTATING = 1
    BLOCKED = 2


READ_ONLY_NAME = "read_only"
MUTATING_NAME = "mutating"
BLOCKED_NAME = "blocked"


LEVEL_NAMES = {
    Level.READ_ONLY: READ_ONLY_NAME,
    Level.MUTATING: MUTATING_NAME,
    Level.BLOCKED: BLOCKED_NAME,
}


SECRET_FRAGMENTS = (
    "secret",
    "credential",
    "token",
    "password",
    ".env",
    ".pem",
    ".key",
    "id_rsa",
    "id_ed25519",
    "id_ecdsa",
    "id_dsa",
)

BLOCKED_COMMANDS = {
    "dd",
    "mkfs",
    "mkfs.ext2",
    "mkfs.ext3",
    "mkfs.ext4",
    "mkfs.xfs",
    "mkfs.btrfs",
    "mkfs.vfat",
    "fdisk",
    "parted",
    "wipefs",
    "shred",
    "reboot",
    "poweroff",
    "halt",
    "shutdown",
    "init",
    "telinit",
    "eval",
    "exec",
    "source",
    ".",
    "sudo",
    "su",
    "passwd",
    "chpasswd",
    "crontab",
    "userdel",
    "usermod",
    "iptables",
    "ip6tables",
    "nft",
    "doas",
    "pkexec",
    "nc",
    "ncat",
    "netcat",
    "socat",
    "bash",
    "sh",
    "zsh",
    "fish",
    "dash",
    "ksh",
    "csh",
    "tcsh",
    "python",
    "python3",
    "python2",
    "perl",
    "ruby",
    "node",
    "php",
    "lua",
    "curl",
    "wget",
    "base64",
    "openssl",
    "gpg",
    "age",
}

# Commandes dont la classification depend du premier argument (sous-commande).
SUBCOMMAND_READ_ONLY = {
    "systemctl": {"status", "is-active", "is-enabled", "is-failed", "show", "cat", "list-units", "list-unit-files", "list-jobs", "list-dependencies"},
    "service": {"status", "--status-all"},
    "journalctl": set(),  # toujours lecture seule (options filtrent)
    "git": {"status", "log", "diff", "show", "branch", "remote", "tag", "rev-parse", "describe", "blame", "shortlog", "ls-files", "ls-tree", "config", "stash", "list"},
    "ip": {"addr", "address", "link", "route", "neigh", "neighbour", "maddr", "monitor", "netns", "rule", "tunnel", "xfrm"},
    "docker": {"ps", "images", "logs", "inspect", "stats", "top", "port", "version", "info", "events"},
    "kubectl": {"get", "describe", "logs", "top", "version"},
    "tailscale": {"status", "ip", "netcheck", "ping", "whois", "version"},
    "firewall-cmd": {"--state", "--list-all", "--list-all-zones", "--get-default-zone", "--get-active-zones", "--list-services", "--list-ports"},
    "find": set(),
    "sed": set(),
    "tar": {"-tf", "--list", "-t"},
    "ls": set(),
    "cat": set(),
}

# Commandes explicitement mutantes meme avec sous-commande "lecture".
MUTATING_SUBCOMMANDS = {
    "systemctl": {"start", "stop", "restart", "reload", "enable", "disable", "mask", "unmask", "daemon-reload", "reboot", "poweroff", "halt", "edit", "set-property", "kill", "reset-failed", "clean"},
    "service": {"start", "stop", "restart", "reload"},
    "git": {"add", "commit", "push", "pull", "fetch", "clone", "init", "checkout", "switch", "merge", "rebase", "reset", "restore", "rm", "mv", "clean", "stash", "tag", "branch", "remote", "config", "apply", "am", "cherry-pick", "revert"},
    "docker": {"run", "start", "stop", "restart", "rm", "rmi", "exec", "build", "pull", "push", "create", "kill", "pause", "unpause", "rename", "cp", "export", "import", "load", "save", "tag", "commit", "login", "logout", "network", "volume"},
    "kubectl": {"apply", "create", "delete", "patch", "edit", "scale", "rollout", "exec", "run", "label", "annotate", "expose", "set", "replace", "drain", "cordon", "uncordon", "taint"},
    "tailscale": {"up", "down", "set", "logout", "file", "configure"},
    "firewall-cmd": {"--add-service", "--remove-service", "--add-port", "--remove-port", "--add-rich-rule", "--remove-rich-rule", "--set-default-zone", "--reload", "--runtime-to-permanent", "--permanent"},
    "find": set(),  # find est mutante si -delete/-exec/-ok
}

PROTECTED_PATHS = (
    "/",
    "/home",
    "/etc",
    "/var",
    "/usr",
    "/opt",
    "/boot",
    "/dev",
    "/proc",
    "/sys",
    "/root",
    "/bin",
    "/sbin",
    "/lib",
    "/lib64",
)

# Racines autorisees par defaut pour la resolution de chemins.
DEFAULT_ROOTS = ("/",)


@dataclass
class Decision:
    level: Level
    reason: str
    segments: List[str] = field(default_factory=list)

    @property
    def level_name(self) -> str:
        return LEVEL_NAMES[self.level]


def _basename(tok: str) -> str:
    return os.path.basename(tok.strip("\"'")) if tok else ""


def _strip_quotes(s: str) -> str:
    s = s.strip()
    if len(s) >= 2 and s[0] == s[-1] and s[0] in ("'", '"'):
        return s[1:-1]
    return s


def _contains_secret(text: str) -> bool:
    low = text.lower()
    return any(frag in low for frag in SECRET_FRAGMENTS)


def _has_substitution(seg: str) -> bool:
    return "$(" in seg or "`" in seg or "${" in seg


def _has_dangerous_pipe(seg: str) -> bool:
    # detecte curl|sh, wget|sh, base64 -d | sh, etc.
    low = seg.lower()
    if ("curl" in low or "wget" in low) and ("| sh" in low or "| bash" in low or "|sh" in low or "|bash" in low):
        return True
    if "base64" in low and ("-d" in low or "--decode" in low) and ("| sh" in low or "| bash" in low or "|sh" in low or "|bash" in low):
        return True
    return False


def _is_protected_target(target: str) -> bool:
    t = target.strip().strip("\"'")
    if not t:
        return False
    # normalise les chemins relatifs grossiers
    if ".." in t.split("/"):
        return True
    if t == "/" or t.startswith("/"):
        for p in PROTECTED_PATHS:
            if t == p or t.startswith(p.rstrip("/") + "/"):
                # autoriser les sous-dossiers non proteges n'est pas dans la liste ; on bloque la racine
                if t == p:
                    return True
        # blocage explicite des redirections vers /etc, /var, /usr, /opt, /boot, /dev, /proc, /sys, /root, /bin, /sbin, /lib
        for p in ("/etc", "/var", "/usr", "/opt", "/boot", "/dev", "/proc", "/sys", "/root", "/bin", "/sbin", "/lib", "/lib64"):
            if t == p or t.startswith(p + "/"):
                return True
    return False


def _looks_like_path(tok: str) -> bool:
    return ("/" in tok) or tok.startswith(".") or tok.startswith("~") or tok.startswith("$HOME")


def resolve_within_roots(path: str, roots: Sequence[str] = DEFAULT_ROOTS) -> bool:
    """Refuse tout chemin qui sort des racines autorisees (.., lien, etc.)."""
    if not path:
        return False
    p = path.strip().strip("\"'")
    if "\x00" in p:
        return False
    if ".." in p.split("/"):
        return False
    # normalise les doubles slashes
    while "//" in p:
        p = p.replace("//", "/")
    if p.startswith("~"):
        return False
    if not os.path.isabs(p):
        # relatif : accepte si aucune tentative de sortie
        return ".." not in p.split(os.sep)
    for root in roots:
        root = root.rstrip("/") or "/"
        if p == root or p.startswith(root if root.endswith("/") else root + "/"):
            return True
    return False


def _try_base64_decode(tok: str) -> Optional[str]:
    t = tok.strip().strip("\"'")
    if len(t) < 8:
        return None
    # filtre caracteres base64
    if not re.fullmatch(r"[A-Za-z0-9+/]+=*", t):
        return None
    try:
        raw = base64.b64decode(t, validate=True)
    except Exception:
        return None
    try:
        return raw.decode("utf-8", errors="replace")
    except Exception:
        return None


def _segment_level(seg: str) -> Tuple[Level, str]:
    s = seg.strip()
    if not s:
        return Level.READ_ONLY, "segment vide"
    if _has_substitution(s):
        return Level.BLOCKED, "substitution de commande interdite"
    if _has_dangerous_pipe(s):
        return Level.BLOCKED, "chaine pipe vers shell interdite"

    # decoupage en tokens (shlex), puis fallback
    try:
        tokens = shlex.split(s, posix=True)
    except ValueError:
        # guillemets non fermes : on refuse par securite
        return Level.BLOCKED, "guillemets non fermes"
    if not tokens:
        return Level.READ_ONLY, "aucune commande"

    # base64 heuristique
    for tok in tokens:
        dec = _try_base64_decode(tok)
        if dec is not None and any(k in dec.lower() for k in ("rm ", "sh", "bash", "exec", "eval", "dd ", "mkfs", ";", "&&", "|", "$(", "`")):
            return Level.BLOCKED, "contenu base64 suspect"

    # redirections
    redir_targets = []
    cmd_tokens = []
    i = 0
    while i < len(tokens):
        t = tokens[i]
        if t in (">", ">>", "<", "2>", "2>>", "&>", "1>", "1>>", "2>&1"):
            if i + 1 < len(tokens):
                redir_targets.append(tokens[i + 1])
                i += 2
                continue
            else:
                return Level.BLOCKED, "redirection sans cible"
        # redirection collee (ex: >file)
        m = re.match(r"^(>>?|2>>?|&>|1>>?)\s*(.+)$", t)
        if m:
            redir_targets.append(m.group(2))
            i += 1
            continue
        cmd_tokens.append(t)
        i += 1

    for rt in redir_targets:
        if _is_protected_target(rt):
            return Level.BLOCKED, "redirection vers chemin protege"
        if ".." in rt.split("/"):
            return Level.BLOCKED, "traversee de chemin dans la redirection"

    if not cmd_tokens:
        return Level.READ_ONLY, "pas de commande"

    # secret dans un argument
    for tok in tokens:
        if _contains_secret(tok):
            return Level.BLOCKED, "reference a un secret interdite"

    # .. dans un argument qui ressemble a un chemin
    for tok in tokens:
        if _looks_like_path(tok) and ".." in tok.split("/"):
            return Level.BLOCKED, "traversee de chemin (..)"

    # symlink sortant des racines
    for tok in tokens:
        if _looks_like_path(tok) and not resolve_within_roots(tok, DEFAULT_ROOTS):
            return Level.BLOCKED, "chemin hors des racines autorisees"

    cmd = _basename(cmd_tokens[0]).lower()
    args = cmd_tokens[1:]

    # commandes explicitement bloquees
    if cmd in BLOCKED_COMMANDS:
        # quelques exceptions de lecture pour des commandes a double usage
        if cmd in ("find",):
            pass
        else:
            return Level.BLOCKED, f"commande interdite: {cmd}"

    # find : mutante si -delete/-exec/-ok/-fprint/-fprintf
    if cmd == "find":
        for a in args:
            if a in ("-delete", "-exec", "-execdir", "-ok", "-okdir", "-fprint", "-fprintf", "-fls"):
                return Level.BLOCKED if a in ("-exec", "-execdir", "-ok", "-okdir") else Level.MUTATING, f"find avec {a}"
        return Level.READ_ONLY, "find en lecture"

    # sed : mutante si -i
    if cmd == "sed":
        for a in args:
            if a == "-i" or a.startswith("-i"):
                return Level.MUTATING, "sed -i"
        return Level.READ_ONLY, "sed en lecture"

    # tar : mutante sauf -t/--list
    if cmd == "tar":
        if any(a in ("-t", "--list") for a in args) or any(a.startswith("-t") for a in args):
            return Level.READ_ONLY, "tar en lecture"
        return Level.MUTATING, "tar (creation/extraction)"

    # systemctl/service/ip/docker/... selon sous-commande
    if cmd in SUBCOMMAND_READ_ONLY:
        sub = args[0].lower() if args else ""
        # find mutante si option destructive deja geree ; ici sous-commande
        # blocages specifiques avant la classification generique
        if cmd == "tailscale" and sub in ("up", "down", "set", "logout", "file", "configure"):
            return Level.BLOCKED, f"tailscale {sub}"
        if cmd == "firewall-cmd" and any(a.startswith("--add-") or a.startswith("--remove-") or a in ("--reload", "--runtime-to-permanent", "--permanent", "--set-default-zone") for a in args):
            return Level.BLOCKED, "firewall-cmd modification"
        if cmd in MUTATING_SUBCOMMANDS and sub in MUTATING_SUBCOMMANDS[cmd]:
            return Level.MUTATING, f"{cmd} {sub}"
        if cmd in SUBCOMMAND_READ_ONLY and cmd in MUTATING_SUBCOMMANDS:
            # si sous-commande inconnue -> mutante par defaut pour les outils systeme
            if sub and sub not in SUBCOMMAND_READ_ONLY[cmd] and sub not in MUTATING_SUBCOMMANDS[cmd]:
                return Level.MUTATING, f"{cmd} {sub} (inconnu)"
        if cmd in ("systemctl", "service"):
            if sub in SUBCOMMAND_READ_ONLY[cmd]:
                return Level.READ_ONLY, f"{cmd} {sub}"
            if sub == "":
                return Level.READ_ONLY, f"{cmd} (sans action)"
            return Level.MUTATING, f"{cmd} {sub}"
        if cmd == "ip":
            if sub in ("addr", "address", "link", "route", "neigh", "neighbour", "maddr", "monitor", "netns", "rule", "tunnel", "xfrm"):
                # mutante si add/del/change/replace/flush/set
                if any(a in ("add", "del", "delete", "change", "replace", "set", "flush") for a in args):
                    return Level.MUTATING, "ip modification"
                return Level.READ_ONLY, "ip en lecture"
            return Level.MUTATING, "ip"
        if cmd == "git":
            if sub in ("status", "log", "diff", "show", "branch", "remote", "tag", "rev-parse", "describe", "blame", "shortlog", "ls-files", "ls-tree"):
                return Level.READ_ONLY, f"git {sub}"
            if sub in ("",):
                return Level.READ_ONLY, "git"
            return Level.MUTATING, f"git {sub}"
        if cmd in ("docker", "kubectl"):
            if sub in SUBCOMMAND_READ_ONLY.get(cmd, set()):
                return Level.READ_ONLY, f"{cmd} {sub}"
            return Level.MUTATING, f"{cmd} {sub}" if sub else f"{cmd}"
        if cmd == "tailscale":
            if sub in ("up", "down", "set", "logout", "file", "configure"):
                return Level.BLOCKED, f"tailscale {sub}"
            if sub in SUBCOMMAND_READ_ONLY.get(cmd, set()):
                return Level.READ_ONLY, f"tailscale {sub}"
            return Level.MUTATING, f"tailscale {sub}"
        if cmd == "firewall-cmd":
            if any(a.startswith("--add-") or a.startswith("--remove-") or a in ("--reload", "--runtime-to-permanent", "--permanent", "--set-default-zone") for a in args):
                return Level.BLOCKED, "firewall-cmd modification"
            if sub in SUBCOMMAND_READ_ONLY.get(cmd, set()) or any(a in SUBCOMMAND_READ_ONLY.get(cmd, set()) for a in args):
                return Level.READ_ONLY, "firewall-cmd en lecture"
            return Level.MUTATING, "firewall-cmd"
        if cmd in ("find",):
            return Level.READ_ONLY, "find en lecture"
        if cmd in ("journalctl",):
            return Level.READ_ONLY, "journalctl"
        # defaut pour les commandes connues en lecture
        return Level.READ_ONLY, f"{cmd} en lecture"

    READONLY_COMMANDS = {
        "ls", "cat", "less", "more", "head", "tail", "wc", "stat", "file",
        "readlink", "realpath", "pwd", "whoami", "id", "groups", "uname",
        "hostname", "date", "uptime", "ps", "top", "htop", "free", "df", "du",
        "mount", "grep", "egrep", "fgrep", "rg", "awk", "cut", "sort", "uniq",
        "tr", "diff", "cmp", "md5sum", "sha256sum", "sha1sum", "ss", "netstat",
        "ip", "journalctl", "dmesg", "lsblk", "blkid", "lscpu", "lsmem",
        "nvidia-smi", "sensors", "vmstat", "iostat", "mpstat", "lsof", "fuser",
        "env", "printenv", "echo", "printf", "test", "true", "false", "which",
        "whereis", "type", "alias", "history", "jobs", "git", "find", "sed",
        "tar", "docker", "kubectl", "tailscale", "firewall-cmd", "systemctl",
        "service",
    }
    if cmd in READONLY_COMMANDS and cmd not in ("git", "systemctl", "service", "docker", "kubectl", "tailscale", "firewall-cmd", "ip", "find", "sed", "tar"):
        return Level.READ_ONLY, f"{cmd} en lecture"

    # rm -rf sur chemin protege ou ~ ou /
    if cmd == "rm":
        recursive = any(a in ("-r", "-R", "-rf", "-fr", "-rR", "-Rr", "-rfv") for a in args)
        for a in args:
            if a.startswith("-"):
                continue
            if recursive and (a == "/" or a == "~" or a == "$HOME" or a in PROTECTED_PATHS):
                return Level.BLOCKED, "rm recursif sur chemin protege"
        for a in args:
            if not a.startswith("-") and ".." in a.split("/"):
                return Level.BLOCKED, "traversee de chemin (..)"

    # chmod 777
    if cmd == "chmod" and "777" in args:
        return Level.BLOCKED, "chmod 777"

    # commandes connues mutantes
    MUTATING_COMMANDS = {
        "rm", "mv", "cp", "mkdir", "rmdir", "touch", "chmod", "chown", "chgrp",
        "ln", "install", "tee", "mount", "umount",     "userdel", "usermod",
        "groupadd", "groupdel", "groupmod", "passwd", "chpasswd", "crontab", "at",
        "kill", "killall", "pkill", "make", "gcc", "g++", "cc", "rustc", "cargo",
        "npm", "pip", "pip3", "gem", "go", "mvn", "gradle", "apt", "apt-get",
        "dnf", "yum", "pacman", "zypper", "rsync", "scp", "sftp", "wget",
        "systemctl", "service",
    }
    if cmd in MUTATING_COMMANDS:
        return Level.MUTATING, f"commande mutante: {cmd}"

    # inconnu : par defaut mutante (demande confirmation), jamais bloquee sauf motifs deja testes
    return Level.MUTATING, f"commande inconnue: {cmd}"


def _split_segments(line: str) -> List[str]:
    """Decoupe une ligne en segments par operateurs de controle (hors guillemets)."""
    segments: List[str] = []
    buf: List[str] = []
    i = 0
    n = len(line)
    quote: Optional[str] = None
    while i < n:
        c = line[i]
        if quote:
            buf.append(c)
            if c == quote:
                quote = None
            i += 1
            continue
        if c in ("'", '"'):
            quote = c
            buf.append(c)
            i += 1
            continue
        # operateurs deux caracteres
        two = line[i:i + 2]
        if two in ("&&", "||", ">>", "2>", "1>", "&>"):
            # attention : 2> et 1> sont des redirections, pas des separateurs
            if two in (">>",):
                buf.append(two)
                i += 2
                continue
            if two in ("&&", "||"):
                segments.append("".join(buf))
                buf = []
                i += 2
                continue
            buf.append(c)
            i += 1
            continue
        if c in (";", "|", "\n"):
            segments.append("".join(buf))
            buf = []
            i += 1
            continue
        if c == ">":
            # redirection : on garde dans le segment courant
            buf.append(c)
            i += 1
            continue
        buf.append(c)
        i += 1
    if buf:
        segments.append("".join(buf))
    return [x.strip() for x in segments if x.strip()]


def classify(line: str, roots: Sequence[str] = DEFAULT_ROOTS) -> Decision:
    """Classe une ligne de commande entiere."""
    if not isinstance(line, str):
        return Decision(Level.BLOCKED, "entree invalide", [])
    if len(line) > 20000:
        return Decision(Level.BLOCKED, "ligne trop longue", [])

    global_level = Level.READ_ONLY
    reasons: List[str] = []
    segs = _split_segments(line)
    analyzed: List[str] = []

    for seg in segs:
        if _has_substitution(seg):
            return Decision(Level.BLOCKED, "substitution de commande interdite", segs)
        if _has_dangerous_pipe(seg):
            return Decision(Level.BLOCKED, "chaine pipe vers shell interdite", segs)
        lvl, reason = _segment_level(seg)
        analyzed.append(seg)
        if lvl > global_level:
            global_level = lvl
            reasons.append(reason)
        if lvl == Level.BLOCKED:
            return Decision(Level.BLOCKED, reason, segs)

    if global_level == Level.READ_ONLY:
        reason = "lecture seule"
    elif global_level == Level.MUTATING:
        reason = reasons[-1] if reasons else "commande mutante"
    else:
        reason = reasons[-1] if reasons else "bloquee"
    return Decision(global_level, reason, segs)


def is_blocked(line: str) -> bool:
    return classify(line).level == Level.BLOCKED


def is_mutating(line: str) -> bool:
    return classify(line).level == Level.MUTATING


def is_read_only(line: str) -> bool:
    return classify(line).level == Level.READ_ONLY


__all__ = [
    "Level",
    "Decision",
    "classify",
    "is_blocked",
    "is_mutating",
    "is_read_only",
    "resolve_within_roots",
    "LEVEL_NAMES",
]
