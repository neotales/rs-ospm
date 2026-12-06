//! End-to-end container tests for programming-language tool OSPM backends.

#![cfg(unix)]

mod common;

use neotales_ospm_core::{
    Install, IsInstalled, List, PackageName, QueryOptions, Remove, Search, Update, UpdateSources,
};
use neotales_ospm_lang_tools::cabal::Cabal;
use neotales_ospm_lang_tools::composer::{Composer, ComposerPackage};
use neotales_ospm_lang_tools::dotnet::{DotnetTool, DotnetToolScope};
use neotales_ospm_lang_tools::gem::Gem;
use neotales_ospm_lang_tools::jbang::{Jbang, JbangAppRef};
use neotales_ospm_lang_tools::luarocks::LuaRocks;
use neotales_ospm_lang_tools::mix::MixEscript;
use neotales_ospm_lang_tools::rv::RvTool;
use neotales_ospm_lang_tools::uv::UvTool;

#[test]
fn uv_tool_container_lifecycle() {
    if !common::opt_in_enabled("uv_tool_container_lifecycle") {
        return;
    }

    let container =
        common::start_sleep_container("ghcr.io/astral-sh/uv", "python3.12-bookworm-slim");
    let dir = tempfile::tempdir().expect("tempdir");
    let wrapper = common::write_wrapper(
        dir.path(),
        "uv",
        container.id(),
        "uv",
        &[(
            "PATH",
            "/root/.local/bin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin",
        )],
    );
    let uv = UvTool::with_executable(&wrapper);
    let pkg = PackageName::new("pycowsay").expect("valid pkg");

    uv.install(&pkg).expect("uv tool install pycowsay");
    assert!(uv.is_installed(&pkg).expect("is_installed"));

    let listed = uv.list("", &QueryOptions::default()).expect("uv tool list");
    assert!(
        listed.iter().any(|p| p.name.as_str() == "pycowsay"),
        "expected pycowsay in {listed:?}"
    );

    uv.update(&pkg).expect("uv tool upgrade pycowsay");
    uv.remove(&pkg).expect("uv tool uninstall pycowsay");
    assert!(!uv.is_installed(&pkg).expect("not installed after remove"));
}

#[test]
fn gem_cli_container_lifecycle() {
    if !common::opt_in_enabled("gem_cli_container_lifecycle") {
        return;
    }

    let container = common::start_sleep_container("ruby", "3.3-slim");
    let dir = tempfile::tempdir().expect("tempdir");
    let wrapper = common::write_wrapper(dir.path(), "gem", container.id(), "gem", &[]);
    let gem = Gem::with_executable(&wrapper);
    let pkg = PackageName::new("paint").expect("valid pkg");

    let results = gem
        .search("paint", &QueryOptions::default())
        .expect("gem search");
    assert!(
        results.iter().any(|p| p.name.as_str() == "paint"),
        "expected paint in search: {results:?}"
    );

    gem.install(&pkg).expect("gem install paint");
    assert!(gem.is_installed(&pkg).expect("is_installed"));

    let listed = gem.list("", &QueryOptions::default()).expect("gem list");
    assert!(
        listed.iter().any(|p| p.name.as_str() == "paint"),
        "expected paint in list: {listed:?}"
    );

    gem.remove(&pkg).expect("gem uninstall paint");
    assert!(!gem.is_installed(&pkg).expect("removed"));
}

#[test]
fn composer_cli_container_lifecycle() {
    if !common::opt_in_enabled("composer_cli_container_lifecycle") {
        return;
    }

    let container = common::start_sleep_container("composer", "2");
    let dir = tempfile::tempdir().expect("tempdir");
    let wrapper = common::write_wrapper(
        dir.path(),
        "composer",
        container.id(),
        "composer",
        &[("COMPOSER_ALLOW_SUPERUSER", "1"), ("HOME", "/tmp")],
    );
    let composer = Composer::with_executable(&wrapper);
    let pkg = ComposerPackage::new("psr/log").expect("valid composer pkg");

    let search = composer.search("psr/log").expect("composer search");
    assert!(!search.is_empty(), "expected non-empty composer search");

    composer
        .install(&pkg)
        .expect("composer global require psr/log");
    assert!(composer.is_installed(&pkg).expect("is_installed"));

    let listed = composer.list().expect("composer global show json");
    assert!(
        listed.iter().any(|p| p.name.as_str() == "psr/log"),
        "expected psr/log in {listed:?}"
    );

    composer
        .update(&pkg)
        .expect("composer global update psr/log");
    composer
        .remove(&pkg)
        .expect("composer global remove psr/log");
    assert!(!composer.is_installed(&pkg).expect("removed"));
}

#[test]
fn luarocks_cli_container_lifecycle() {
    if !common::opt_in_enabled("luarocks_cli_container_lifecycle") {
        return;
    }

    let container = common::start_sleep_container("alpine", "3.21");
    common::exec_shell(
        container.id(),
        "apk add --no-cache lua5.4 luarocks5.4 >/dev/null && ln -sf /usr/bin/luarocks-5.4 /usr/local/bin/luarocks || ln -sf \"$(command -v luarocks-5.4 || command -v luarocks)\" /usr/local/bin/luarocks",
    );
    let dir = tempfile::tempdir().expect("tempdir");
    let wrapper = common::write_wrapper(dir.path(), "luarocks", container.id(), "luarocks", &[]);
    let rocks = LuaRocks::with_executable(&wrapper);
    let pkg = PackageName::new("inspect").expect("valid rock");

    let search = rocks
        .search("inspect", &QueryOptions::default())
        .expect("luarocks search inspect");
    assert!(
        search.iter().any(|p| p.name.as_str() == "inspect"),
        "expected inspect in luarocks search: {search:?}"
    );

    rocks.install(&pkg).expect("luarocks install inspect");
    assert!(rocks.is_installed(&pkg).expect("is_installed"));

    let listed = rocks
        .list("", &QueryOptions::default())
        .expect("luarocks list");
    assert!(
        listed.iter().any(|p| p.name.as_str() == "inspect"),
        "expected inspect in {listed:?}"
    );

    rocks.remove(&pkg).expect("luarocks remove inspect");
    assert!(!rocks.is_installed(&pkg).expect("removed"));
}

#[test]
fn dotnet_tool_container_lifecycle() {
    if !common::opt_in_enabled("dotnet_tool_container_lifecycle") {
        return;
    }

    let container = common::start_sleep_container("mcr.microsoft.com/dotnet/sdk", "9.0-alpine");
    let dir = tempfile::tempdir().expect("tempdir");
    let wrapper = common::write_wrapper(
        dir.path(),
        "dotnet",
        container.id(),
        "dotnet",
        &[
            ("DOTNET_CLI_TELEMETRY_OPTOUT", "1"),
            ("DOTNET_NOLOGO", "1"),
            ("HOME", "/root"),
        ],
    );
    let dotnet = DotnetTool::with_executable(&wrapper).with_scope(DotnetToolScope::Global);
    let pkg = PackageName::new("dotnetsay").expect("valid dotnet tool");

    let search = dotnet
        .search("dotnetsay", &QueryOptions::default())
        .expect("dotnet tool search");
    assert!(
        search.iter().any(|p| p.name.as_str() == "dotnetsay"),
        "expected dotnetsay in search: {search:?}"
    );

    dotnet
        .install(&pkg)
        .expect("dotnet tool install -g dotnetsay");
    assert!(dotnet.is_installed(&pkg).expect("is_installed"));

    let listed = dotnet
        .list("", &QueryOptions::default())
        .expect("dotnet tool list");
    assert!(
        listed.iter().any(|p| p.name.as_str() == "dotnetsay"),
        "expected dotnetsay in {listed:?}"
    );

    dotnet
        .update(&pkg)
        .expect("dotnet tool update -g dotnetsay");
    dotnet
        .remove(&pkg)
        .expect("dotnet tool uninstall -g dotnetsay");
    assert!(!dotnet.is_installed(&pkg).expect("removed"));
}

#[test]
fn jbang_cli_container_lifecycle() {
    if !common::opt_in_enabled("jbang_cli_container_lifecycle") {
        return;
    }

    let container = common::start_sleep_container("eclipse-temurin", "21-jdk");
    common::exec_shell(
        container.id(),
        "apt-get update -qq && DEBIAN_FRONTEND=noninteractive apt-get install -y -qq curl unzip >/dev/null && curl -Ls https://sh.jbang.dev | bash -s - --version && cat <<'EOF' >/tmp/VaelgetHello.java\nclass VaelgetHello {\n    public static void main(String[] args) { System.out.println(\"hello\"); }\n}\nEOF",
    );
    let dir = tempfile::tempdir().expect("tempdir");
    let wrapper = common::write_wrapper(
        dir.path(),
        "jbang",
        container.id(),
        "/root/.jbang/bin/jbang",
        &[
            ("HOME", "/root"),
            (
                "PATH",
                "/root/.jbang/bin:/usr/local/openjdk-21/bin:/usr/bin:/bin",
            ),
        ],
    );
    let jbang = Jbang::with_executable(&wrapper).with_force(true);
    let app_ref = JbangAppRef::new("/tmp/VaelgetHello.java").expect("valid jbang ref");
    let name = PackageName::new("vaelget-hello").expect("valid app name");

    jbang
        .install(&app_ref, Some(&name))
        .expect("jbang app install");
    assert!(jbang.is_installed(&name).expect("is_installed"));

    let listed = jbang.list().expect("jbang app list");
    assert!(
        listed.iter().any(|p| p.name.as_str() == "vaelget-hello"),
        "expected vaelget-hello in {listed:?}"
    );

    jbang.uninstall(&name).expect("jbang app uninstall");
    assert!(!jbang.is_installed(&name).expect("removed"));
}

#[test]
fn mix_escript_container_lifecycle() {
    if !common::opt_in_enabled("mix_escript_container_lifecycle") {
        return;
    }

    let container = common::start_sleep_container("elixir", "1.18-otp-27-slim");
    common::exec_shell(
        container.id(),
        "apt-get update -qq && DEBIAN_FRONTEND=noninteractive apt-get install -y -qq ca-certificates >/dev/null && mix local.hex --force >/dev/null && mix local.rebar --force >/dev/null",
    );
    let dir = tempfile::tempdir().expect("tempdir");
    let wrapper = common::write_wrapper(
        dir.path(),
        "mix",
        container.id(),
        "mix",
        &[
            ("HOME", "/root"),
            ("MIX_HOME", "/root/.mix"),
            ("HEX_HOME", "/root/.hex"),
        ],
    );
    let mix = MixEscript::with_executable(&wrapper).with_force(true);
    // `earmark` builds quickly and exposes the `earmark` escript binary.
    let escript = PackageName::new("earmark").expect("valid escript pkg");

    mix.install(&escript)
        .expect("mix escript.install hex earmark --force");
    assert!(mix.is_installed(&escript).expect("is_installed"));

    let listed = mix.list("", &QueryOptions::default()).expect("mix escript");
    assert!(
        listed.iter().any(|p| p.name.as_str() == "earmark"),
        "expected earmark in {listed:?}"
    );

    mix.remove(&escript).expect("mix escript.uninstall earmark");
    assert!(!mix.is_installed(&escript).expect("removed"));
}

#[test]
fn cabal_cli_container_query_and_search() {
    if !common::opt_in_enabled("cabal_cli_container_query_and_search") {
        return;
    }

    let container = common::start_sleep_container("haskell", "9.6-slim");
    let dir = tempfile::tempdir().expect("tempdir");
    let wrapper = common::write_wrapper(
        dir.path(),
        "cabal",
        container.id(),
        "cabal",
        &[("HOME", "/root")],
    );
    let cabal = Cabal::with_executable(&wrapper);

    cabal
        .update_sources()
        .expect("cabal update inside haskell container");
    let found = cabal
        .search("hello", &QueryOptions::default())
        .expect("cabal list --simple-output hello");
    assert!(
        found.iter().any(|p| p.name.as_str() == "hello"),
        "expected `hello` in cabal search: {found:?}"
    );

    let installed = cabal
        .list("", &QueryOptions::default())
        .expect("cabal list empty installdir");
    assert!(installed.is_empty());
}

#[test]
fn rv_tool_container_smoke() {
    if !common::opt_in_enabled("rv_tool_container_smoke") {
        return;
    }

    let container = common::start_sleep_container("ubuntu", "24.04");
    common::exec_shell(
        container.id(),
        "apt-get update -qq && DEBIAN_FRONTEND=noninteractive apt-get install -y -qq curl ca-certificates xz-utils >/dev/null && curl -LsSf https://rv.dev/install | sh && /root/.local/bin/rv ruby install 3.4",
    );
    let dir = tempfile::tempdir().expect("tempdir");
    let wrapper = common::write_wrapper(
        dir.path(),
        "rv",
        container.id(),
        "/root/.local/bin/rv",
        &[
            ("HOME", "/root"),
            ("PATH", "/root/.local/bin:/usr/bin:/bin"),
        ],
    );
    let rv = RvTool::with_executable(&wrapper);
    // Verify `rv tool list` executes cleanly with the real Spinel `rv` binary.
    let listed = rv.list("", &QueryOptions::default()).expect("rv tool list");
    let pkg = PackageName::new("kramdown").expect("valid gem cli tool name");
    let _ = listed;
    rv.install(&pkg).expect("rv tool install kramdown");
    assert!(rv.is_installed(&pkg).expect("rv tool is_installed"));
    rv.remove(&pkg).expect("rv tool uninstall kramdown");
    assert!(!rv.is_installed(&pkg).expect("rv tool removed"));
}
