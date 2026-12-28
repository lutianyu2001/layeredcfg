"""Text values that refer to entries of pass, `ref+pass://<entry>` and `{ref+pass://<entry>}`, through the Python
face, with a program of the test's own in the place of pass."""

import os
import time

import pytest

from layeredcfg import Config, ConfigError, InvalidValue, PassError

DEFAULTS = """\
[server]
port = 8420
host = "0.0.0.0"

[notify]
token = ""
"""

FAKE_PASS = r"""#!/bin/sh
[ "$1" = show ] && [ "$#" = 2 ] || { echo "usage: $0 show <entry>" >&2; exit 2; }
case "$2" in
  app/token) printf 'secret-token\nsecond line\n' ;;
  app/crlf) printf 'crlf-value\r\n' ;;
  app/user) printf 'app\n' ;;
  db/app) printf 'pw\nusername: sky\nurl:\thttps://x:1\n\n' ;;
  app/latin1) printf 'caf\351\n' ;;
  app/slow) sleep 5 ;;
  count/*) echo called >> "${2#count}"; echo counted ;;
  missing/*) echo "Error: $2 is not in the password store." >&2; exit 1 ;;
  *) printf '%s|%s\n' "$#" "$2" ;;
esac
"""


@pytest.fixture
def defaults(tmp_path):
    path = tmp_path / "defaults.toml"
    path.write_text(DEFAULTS)
    return path


@pytest.fixture
def fake_pass(tmp_path):
    program = tmp_path / "bin" / "pass"
    program.parent.mkdir()
    program.write_text(FAKE_PASS)
    program.chmod(0o755)
    return program


def make(defaults, fake_pass, **kwargs):
    given = {"prefix": "APP_", "environ": {}, "pass_program": fake_pass}
    return Config(defaults, **{**given, **kwargs})


def test_a_text_setting_takes_its_value_from_the_entries_it_refers_to(defaults, fake_pass):
    environ = {"APP_SERVER_HOST": "ref+pass://app/token"}
    config = make(defaults, fake_pass, environ=environ)
    assert config.server.host == "secret-token" and config.get("server.host") == "secret-token"
    assert config.source("server.host") == "env" and config.references("server.host") == ["app/token"]
    assert str(config.path("server.host")).endswith("secret-token")
    assert config.shown("server.host") == "***" and config.references("server.port") == []
    environ["APP_SERVER_HOST"] = "postgres://{ref+pass://app/user}:{ref+pass://app/token}@db.local/app"
    assert config.server.host == "postgres://app:secret-token@db.local/app"
    assert config.references("server.host") == ["app/user", "app/token"]
    environ["APP_SERVER_HOST"] = "{{ref+pass://x} {ref+pass://app/crlf}"
    assert config.server.host == "{ref+pass://x} crlf-value"
    entry = "a b;$(touch x)'\"*"
    environ["APP_SERVER_HOST"] = f"ref+pass://{entry}"
    assert config.server.host == f"2|{entry}"
    # What pass gives is not read for references.
    environ["APP_SERVER_HOST"] = "ref+pass://{ref+pass://app/token}"
    assert config.server.host == "2|{ref+pass://app/token}"


def test_pass_is_looked_up_on_path_by_default(defaults, fake_pass, monkeypatch):
    monkeypatch.setenv("PATH", f"{fake_pass.parent}{os.pathsep}{os.environ.get('PATH', '')}")
    config = Config(defaults, prefix="APP_", environ={"APP_NOTIFY_TOKEN": "ref+pass://app/token"})
    assert config.notify.token == "secret-token"


def test_every_layer_but_the_defaults_takes_references(defaults, fake_pass, tmp_path):
    file = tmp_path / ".env"
    file.write_text('ENTRY=app/token\nAPP_SERVER_HOST="ref+pass://${ENTRY}"\n')
    user = tmp_path / "user.toml"
    user.write_text('[notify]\ntoken = "x{ref+pass://app/crlf}"\n')
    config = make(defaults, fake_pass, files=[file], user_files=[user])
    assert config.server.host == "secret-token" and config.source("server.host") == "file"
    assert config.notify.token == "xcrlf-value" and config.source("notify.token") == "user"
    config.set("notify.token", "ref+pass://app/user")
    assert config.notify.token == "app" and config.source("notify.token") == "override"
    bad = tmp_path / "bad.toml"
    bad.write_text('token = "ref+pass://app/token"\n')
    with pytest.raises(ConfigError, match="refers to pass"):
        Config(bad)
    bad.write_text('token = "{{ref+pass://x}"\n')
    assert Config(bad, environ={}).token == "{ref+pass://x}"


def test_a_reference_for_a_setting_that_is_not_text_does_not_convert(defaults, fake_pass):
    config = make(defaults, fake_pass, environ={"APP_SERVER_PORT": "ref+pass://app/port"})
    for read in [config.get, config.references]:
        with pytest.raises(InvalidValue):
            read("server.port")


def test_a_reference_written_wrongly_is_an_error_and_a_problem_found_without_running_pass(defaults, tmp_path):
    environ = {"APP_NOTIFY_TOKEN": "x{ref+pass://app/token", "APP_SERVER_HOST": "ref+pass://-x"}
    config = Config(defaults, prefix="APP_", environ=environ, pass_program=tmp_path / "nonexistent")
    assert config.problems() == {
        "server.host": "cannot read `server.host` from the pass entry '-x': no entry has such a name (empty, beginning "
        "with `-`, or with a NUL or a line break), written in the environment variable `APP_SERVER_HOST`",
        "notify.token": "cannot read `notify.token` from pass: a `{ref+pass://` in it is never closed by `}`, written in the "
        "environment variable `APP_NOTIFY_TOKEN`",
    }
    # The `problems` say what `get` says.
    for key in ["server.host", "notify.token"]:
        with pytest.raises(PassError) as raised:
            config.get(key)
        assert config.problems()[key].startswith(str(raised.value))
    assert raised.value.failure == "unclosed" and raised.value.entry is None
    with pytest.raises(PassError) as raised:
        config.references("server.host")
    assert raised.value.failure == "bad_entry" and raised.value.entry == "-x"
    with pytest.raises(PassError):
        config.set("server.host", "{ref+pass://x")
    assert config.source("server.host") == "env"
    environ["APP_NOTIFY_TOKEN"] = "public {ref+pass://app/token}"
    assert config.shown("notify.token") == "***"


def test_each_way_pass_can_fail_is_a_pass_error_with_the_entry_and_what_pass_said(defaults, fake_pass, tmp_path):
    environ = {}
    config = make(defaults, fake_pass, environ=environ)

    def fail(entry, within=config):
        environ["APP_NOTIFY_TOKEN"] = f"ref+pass://{entry}"
        with pytest.raises(PassError) as raised:
            within.notify.token
        error = raised.value
        assert isinstance(error, ConfigError) and error.key == "notify.token" and error.entry == entry
        assert str(error) == f"cannot read `notify.token` from the pass entry {entry!r}: {error.reason}"
        assert error.__context__ is None
        return error

    error = fail("missing/x")
    assert error.failure == "failed"
    assert error.reason == f"`{fake_pass}` exited with status 1: Error: missing/x is not in the password store."
    assert fail("app/latin1").failure == "not_utf8"
    for entry in ["", "-x", "a\nb", "a\x00b"]:
        assert fail(entry).failure == "bad_entry"
    started = time.monotonic()
    assert fail("app/slow", make(defaults, fake_pass, environ=environ, pass_timeout=0.3)).failure == "timed_out"
    assert time.monotonic() - started < 3
    missing = make(defaults, fake_pass, environ=environ, pass_program=tmp_path / "nonexistent")
    assert fail("app/token", missing).failure == "not_started"
    with pytest.raises(ValueError):
        make(defaults, fake_pass, pass_timeout=-1)
    # A timeout past what the clock can hold is none.
    patient = make(defaults, fake_pass, environ={"APP_NOTIFY_TOKEN": "ref+pass://app/token"}, pass_timeout=1e19)
    assert patient.notify.token == "secret-token"


def test_messages_of_pass_can_be_given_in_a_program_s_own_words(defaults, fake_pass):
    environ = {"APP_NOTIFY_TOKEN": "ref+pass://missing/x", "APP_SERVER_HOST": "{ref+pass://x"}
    messages = {
        "pass_error": lambda key, entry, failure, reason, **_: f"{key}: {failure} reading {entry}",
        "pass_unclosed": "{key}: {failure}",
    }
    config = make(defaults, fake_pass, environ=environ, messages=messages)
    with pytest.raises(PassError, match="^notify.token: failed reading missing/x$"):
        config.notify.token
    with pytest.raises(PassError, match="^server.host: unclosed$"):
        config.server.host
    assert config.problems()["server.host"] == "server.host: unclosed, written in the environment variable `APP_SERVER_HOST`"


def test_an_entry_is_read_once_until_reload_and_its_value_is_in_no_message(defaults, fake_pass, tmp_path):
    calls = tmp_path / "calls"
    environ = {"APP_NOTIFY_TOKEN": f"ref+pass://count{calls}", "APP_SERVER_HOST": "ref+pass://app/token"}
    config = make(defaults, fake_pass, environ=environ)
    assert not calls.exists()
    assert config.notify.token == "counted" and config.notify.token == "counted"
    assert calls.read_text().count("called") == 1
    config.reload_files()
    assert config.notify.token == "counted" and calls.read_text().count("called") == 2
    assert config.server.host == "secret-token"
    environ["APP_SERVER_PORT"] = "{ref+pass://app/token}"
    for shown in [repr(config), repr(config.snapshot()), str(config.problems()), repr(config.shown("server.host"))]:
        assert "secret-token" not in shown


def test_persist_writes_the_references_never_what_pass_gives(defaults, tmp_path):
    file = tmp_path / ".env"
    file.write_text("A=1\n")
    config = Config(defaults, prefix="APP_", environ={}, files=[file], persisted={"server.host"},
                    pass_program=tmp_path / "nonexistent")
    value = "postgres://app:{ref+pass://db/app}@db.local/app"
    assert config.persist("server.host", value) == value
    assert file.read_text() == f"A=1\nAPP_SERVER_HOST='{value}'\n"
    config.reload_files()
    assert config.references("server.host") == ["db/app"] and config.shown("server.host") == "***"


def test_a_fragment_takes_a_line_by_its_number_or_a_field_by_its_name(defaults, fake_pass, tmp_path):
    calls = tmp_path / "calls"
    environ = {}
    config = make(defaults, fake_pass, environ=environ)
    for value, expected in [
        ("ref+pass://db/app#1", "pw"),
        ("ref+pass://db/app#2", "username: sky"),
        ("ref+pass://db/app#4", ""),
        ("ref+pass://db/app#username", "sky"),
        ("ref+pass://db/app#url", "https://x:1"),
        ("postgres://{ref+pass://db/app#username}:{ref+pass://db/app}@db.local/app", "postgres://sky:pw@db.local/app"),
        ("ref+pass://a#b#1", "2|a#b"),
    ]:
        environ["APP_SERVER_HOST"] = value
        assert config.server.host == expected, value
    environ["APP_SERVER_HOST"] = "{ref+pass://db/app#username}{ref+pass://a#b#1}"
    assert config.references("server.host") == ["db/app#username", "a#b#1"]
    for value, failure, fragment, reason in [
        ("ref+pass://db/app#5", "no_line", "5", "it has no line 5"),
        ("ref+pass://db/app#password", "no_field", "password", 'it has no field "password"'),
    ]:
        environ["APP_SERVER_HOST"] = value
        with pytest.raises(PassError) as raised:
            config.server.host
        error = raised.value
        assert (error.failure, error.entry, error.fragment, error.reason) == (failure, "db/app", fragment, reason)
        assert str(error) == f"cannot read `server.host` from the pass entry 'db/app': {reason}"
        assert "sky" not in repr(error.args) and "pw" not in str(error)
    # One run of pass for an entry, whichever lines are taken of it.
    environ["APP_SERVER_HOST"] = f"{{ref+pass://count{calls}}}{{ref+pass://count{calls}#1}}"
    assert config.server.host == "countedcounted" and calls.read_text().count("called") == 1


def test_a_fragment_that_is_no_line_number_or_field_is_a_problem_found_without_running_pass(defaults, tmp_path):
    environ = {"APP_SERVER_HOST": "ref+pass://db/app#01", "APP_NOTIFY_TOKEN": "x{ref+pass://db/app#}"}
    config = Config(defaults, prefix="APP_", environ=environ, pass_program=tmp_path / "nonexistent")
    reason = "is no line number or field (it is empty, 0, a number beginning with 0, or too large)"
    assert config.problems() == {
        "server.host": f"cannot read `server.host` from the pass entry 'db/app': `#01` {reason}, written in the "
        "environment variable `APP_SERVER_HOST`",
        "notify.token": f"cannot read `notify.token` from the pass entry 'db/app': `#` {reason}, written in the "
        "environment variable `APP_NOTIFY_TOKEN`",
    }
    for fragment in ["0", "01", ""]:
        with pytest.raises(PassError) as raised:
            config.set("server.host", f"ref+pass://db/app#{fragment}")
        assert raised.value.failure == "bad_fragment" and raised.value.fragment == fragment


def test_with_references_off_the_text_is_as_written_and_pass_never_runs(fake_pass, tmp_path):
    calls = tmp_path / "calls"
    whole = f"ref+pass://count{calls}"
    inside = f"x{{ref+pass://count{calls}#username}}y {{{{ref+pass://z}}"
    defaults = tmp_path / "defaults.toml"
    defaults.write_text(f'[server]\nhost = "{whole}"\n\n[notify]\ntoken = "{{ref+pass://"\n')
    file = tmp_path / ".env"
    file.write_text(f"APP_NOTIFY_TOKEN='{inside}'\n")
    environ = {}
    config = make(
        defaults, fake_pass, environ=environ, files=[file], persisted={"notify.token"}, secret={"server.host"},
        pass_references=False,
    )
    assert config.server.host == whole and config.notify.token == inside
    assert config.shown("server.host") == "***" and config.shown("notify.token") == inside
    assert config.references("notify.token") == [] and config.problems() == {}
    for value in ["{ref+pass://x", "ref+pass://-x", "ref+pass://x#0"]:
        config.set("notify.token", value)
        assert config.notify.token == value
        config.unset("notify.token")
        assert config.persist("notify.token", value) == value and config.notify.token == value
        environ["APP_SERVER_HOST"] = value
        assert config.server.host == value
    assert not calls.exists()
