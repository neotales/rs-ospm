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

// Container tags are pinned by their multi-architecture index digests resolved
// on 2026-12-14 with `docker buildx imagetools inspect <image>:<tag> --format
// '{{.Manifest.Digest}}'`. The tag text cannot override the content digest.
const UV_IMAGE: &str = "ghcr.io/astral-sh/uv";
const UV_TAG: &str = "python3.12-bookworm-slim@sha256:e5b65587bce7de595f299855d7385fe7fca39b8a74baa261ba1b7147afa78e58";
const RUBY_IMAGE: &str = "ruby";
const RUBY_TAG: &str =
    "3.3-slim@sha256:cda9dadf8f3f78c2e0021dc2932170ddf461ff1269ab96e0f931320a315c7b7c";
const COMPOSER_IMAGE: &str = "composer";
const COMPOSER_TAG: &str =
    "2@sha256:7300b1d7254fa3d1db0d6b30f006f7898fc768f28db6720607cb66e59566032f";
const ALPINE_IMAGE: &str = "alpine";
const ALPINE_TAG: &str =
    "3.21@sha256:bc21487101ae47172509130ee1092cc273a831968d64b617776d1f69c81e42ab";
const DOTNET_IMAGE: &str = "mcr.microsoft.com/dotnet/sdk";
const DOTNET_TAG: &str =
    "9.0-alpine@sha256:7bfcc502abdb2483b9b8d0ada3ac2b77fb888aa1824ffe0bb2ad400bc6a9b339";
const TEMURIN_IMAGE: &str = "eclipse-temurin";
const TEMURIN_TAG: &str =
    "21-jdk@sha256:a23dfdaf46f0fed2a5332565fe504fc02cfe0149ca68f6a58722ab96020cf68d";
const ELIXIR_IMAGE: &str = "elixir";
const ELIXIR_TAG: &str =
    "1.18-otp-27-slim@sha256:bd13dbe241726b81e44b2676ca09494fb8808dc77b005cf0ee20ac3e7029fc26";
const HASKELL_IMAGE: &str = "haskell";
const HASKELL_TAG: &str =
    "9.6-slim@sha256:3abe1175a5466fe760ed90937b32b42be340281b6707dace6d5addea2148d05e";
const UBUNTU_IMAGE: &str = "ubuntu";
const UBUNTU_TAG: &str =
    "24.04@sha256:168a88cc61bdd95c8f871e3903d4e0a525e340c2b28a70dadd6d1503ecc7c391";

// Pinned release artifacts verified by SHA-256 before extraction or execution.
const JBANG_VERSION: &str = "0.145.0";
const JBANG_LINUX_X64_SHA256: &str =
    "8e6a9b6c74e7483e46fb85338e1e6f8fe7129b3e300316b323454b780d628e13";
const RV_VERSION: &str = "0.7.2";
const RV_LINUX_X64_SHA256: &str =
    "b8279cd38eef705af1b8b273b356ec0a478e6d1023e1e89883a7249f177fd3e0";

#[test]
fn uv_tool_container_lifecycle() {
    if !common::opt_in_enabled("uv_tool_container_lifecycle") {
        return;
    }

    let container = common::start_sleep_container(UV_IMAGE, UV_TAG);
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

    let container = common::start_sleep_container(RUBY_IMAGE, RUBY_TAG);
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

    let container = common::start_sleep_container(COMPOSER_IMAGE, COMPOSER_TAG);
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

    let container = common::start_sleep_container(ALPINE_IMAGE, ALPINE_TAG);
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

    let container = common::start_sleep_container(DOTNET_IMAGE, DOTNET_TAG);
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

    let container = common::start_sleep_container(TEMURIN_IMAGE, TEMURIN_TAG);
    common::exec_shell(
        container.id(),
        &format!(
            r#"apt-get update -qq && DEBIAN_FRONTEND=noninteractive apt-get install -y -qq curl unzip >/dev/null && \
curl -fsSL -o /tmp/jbang.zip https://github.com/jbangdev/jbang/releases/download/v{version}/jbang-{version}-linux-x64.zip && \
printf '%s  %s\n' '{sha256}' /tmp/jbang.zip | sha256sum -c - && \
unzip -q /tmp/jbang.zip -d /opt && \
cat <<'EOF' >/tmp/VaelgetHello.java
class VaelgetHello {{
    public static void main(String[] args) {{ System.out.println("hello"); }}
}}
EOF"#,
            version = JBANG_VERSION,
            sha256 = JBANG_LINUX_X64_SHA256,
        ),
    );
    let jbang_bin = format!("/opt/jbang-{JBANG_VERSION}/bin/jbang");
    let jbang_path = format!(
        "/root/.jbang/bin:/opt/jbang-{JBANG_VERSION}/bin:/usr/local/openjdk-21/bin:/usr/bin:/bin"
    );
    let dir = tempfile::tempdir().expect("tempdir");
    let wrapper = common::write_wrapper(
        dir.path(),
        "jbang",
        container.id(),
        &jbang_bin,
        &[("HOME", "/root"), ("PATH", jbang_path.as_str())],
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

    let container = common::start_sleep_container(ELIXIR_IMAGE, ELIXIR_TAG);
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

    let container = common::start_sleep_container(HASKELL_IMAGE, HASKELL_TAG);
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

    let container = common::start_sleep_container(UBUNTU_IMAGE, UBUNTU_TAG);
    common::exec_shell(
        container.id(),
        &format!(
            r#"apt-get update -qq && DEBIAN_FRONTEND=noninteractive apt-get install -y -qq curl ca-certificates xz-utils >/dev/null && \
curl -fsSL -o /tmp/rv.tar.xz https://github.com/spinel-coop/rv/releases/download/v{version}/rv-x86_64-unknown-linux-gnu.tar.xz && \
printf '%s  %s\n' '{sha256}' /tmp/rv.tar.xz | sha256sum -c - && \
mkdir -p /root/.local/bin && \
tar -xJf /tmp/rv.tar.xz --strip-components=1 -C /root/.local/bin && \
/root/.local/bin/rv ruby install 3.4"#,
            version = RV_VERSION,
            sha256 = RV_LINUX_X64_SHA256,
        ),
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
