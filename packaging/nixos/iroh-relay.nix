# NixOS module: a self-hosted, key-admitted Iroh relay for `mneme sync`.
#
# `mneme-iroh-relay.service` runs `iroh-relay` with an access allowlist of
# enrolled Ed25519 endpoint ids, so only the listed devices can relay through
# it; every other endpoint, banned ones included, is refused at connect time.
# Each admitted client's incoming bytes are rate limited. Devices point at it
# with the fail-closed private-only relay policy:
#
#   mneme sync serve VAULT --scope project:lab \
#     --relay-mode private-only --relay-url https://relay.example:8443
#
# Usage, from a flake that has this repository as input `mneme`:
#
#   imports = [ "${mneme}/packaging/nixos/iroh-relay.nix" ];
#   services.mneme.irohRelay = {
#     enable = true;
#     listenAddr = "[::]:8443";
#     tlsCertFile = "/var/lib/acme/relay.example/cert.pem";
#     tlsKeyFile = "/var/lib/acme/relay.example/key.pem";
#     enrolledEndpoints = [ "<64 hex digits from `mneme sync identity`>" ];
#     bannedEndpoints = [ ];
#     rateLimitKibPerSec = 2048;
#     openFirewall = true;
#   };
#
# The service runs as a dynamic user with no capabilities, so both listen
# ports must be unprivileged (1024 or above). TLS files are handed to the
# unit with `LoadCredential=`, so they may stay readable by root only.
#
# A ban is a key that must never be enrolled: an endpoint may not appear in
# both lists, and the allowlist the relay enforces is the enrolled list minus
# the banned one. The same policy is written to
# `/etc/mneme/iroh-relay-admission.json`, the file
# `mneme sync doctor --admission-policy` reads to say whether a given peer
# would be admitted. `maxPeersPerEndpoint` is recorded there for that check;
# `iroh-relay` itself has no per-endpoint connection cap.
{
  config,
  lib,
  pkgs,
  utils,
  ...
}:
let
  cfg = config.services.mneme.irohRelay;
  unit = "mneme-iroh-relay";
  credentials = "/run/credentials/${unit}.service";

  isEndpointId = key: builtins.match "[0-9a-fA-F]{64}" key != null;
  canonical = map lib.toLower;
  enrolled = lib.unique (canonical cfg.enrolledEndpoints);
  banned = lib.unique (canonical cfg.bannedEndpoints);
  overlap = lib.intersectLists enrolled banned;
  allowlist = lib.subtractLists banned enrolled;

  # A socket address `iroh-relay` accepts: an IPv4 address or a bracketed
  # IPv6 address, then a port.
  addrParts =
    addr: builtins.match "([[][0-9a-fA-F:.]+[]]|[0-9]{1,3}([.][0-9]{1,3}){3}):([1-9][0-9]{0,4})" addr;
  portOf =
    addr:
    let
      parts = addrParts addr;
    in
    if parts == null then 0 else lib.toInt (lib.last parts);
  isListenAddr = addr: portOf addr >= 1024 && portOf addr <= 65535;

  tls = cfg.tlsCertFile != null && cfg.tlsKeyFile != null;
  rateBytes = cfg.rateLimitKibPerSec * 1024;
  # Twice the steady rate, within the `u32` the relay reads.
  burstBytes = lib.min (rateBytes * 2) 4294967295;

  relayConfig = {
    enable_relay = true;
    http_bind_addr = if tls then cfg.httpListenAddr else cfg.listenAddr;
    enable_quic_addr_discovery = false;
    enable_metrics = false;
    access.allowlist = allowlist;
    limits.client.rx = {
      bytes_per_second = rateBytes;
      max_burst_bytes = burstBytes;
    };
  }
  // lib.optionalAttrs tls {
    tls = {
      https_bind_addr = cfg.listenAddr;
      cert_mode = "Manual";
      manual_cert_path = "${credentials}/cert";
      manual_key_path = "${credentials}/key";
    };
  };
  configFile = (pkgs.formats.toml { }).generate "mneme-iroh-relay.toml" relayConfig;

  admissionPolicy = pkgs.writeText "mneme-iroh-relay-admission.json" (
    builtins.toJSON {
      enrolledEndpoints = enrolled;
      bannedEndpoints = banned;
      maxPeersPerEndpoint = cfg.maxPeersPerEndpoint;
      rateLimitKibPerSec = cfg.rateLimitKibPerSec;
    }
  );

  # systemd command lines are not shell: quote and escape each argument.
  relayCommand = utils.escapeSystemdExecArgs [
    (lib.getExe cfg.package)
    "--config-path"
    configFile
  ];

  listenPorts = [ (portOf cfg.listenAddr) ] ++ lib.optional tls (portOf cfg.httpListenAddr);
in
{
  options.services.mneme.irohRelay = {
    enable = lib.mkEnableOption "a self-hosted key-admitted Iroh relay for `mneme sync`";

    package = lib.mkPackageOption pkgs "iroh-relay" { };

    listenAddr = lib.mkOption {
      type = lib.types.str;
      default = "[::]:8443";
      example = "0.0.0.0:3340";
      description = ''
        Socket address the relay serves on: HTTPS when `tlsCertFile` is set,
        plain HTTP otherwise. An IPv4 address or bracketed IPv6 address and an
        unprivileged port (1024–65535).
      '';
    };

    httpListenAddr = lib.mkOption {
      type = lib.types.str;
      default = "[::]:8080";
      description = ''
        With TLS, the plain-HTTP socket address for the relay's captive-portal
        check; unused without TLS. Unprivileged port, distinct from `listenAddr`.
      '';
    };

    tlsCertFile = lib.mkOption {
      type = lib.types.nullOr lib.types.str;
      default = null;
      description = ''
        Absolute path of the PEM certificate chain, read at start (a string,
        so the file is never copied into the Nix store); set together with
        `tlsKeyFile`.
      '';
    };

    tlsKeyFile = lib.mkOption {
      type = lib.types.nullOr lib.types.str;
      default = null;
      description = ''
        Absolute path of the PEM private key, read at start and never copied
        into the Nix store; set together with `tlsCertFile`.
      '';
    };

    enrolledEndpoints = lib.mkOption {
      type = lib.types.nonEmptyListOf lib.types.str;
      example = [ "<64 hex digits>" ];
      description = ''
        Ed25519 endpoint ids (`mneme sync identity`) the relay admits. Every
        other endpoint is refused.
      '';
    };

    bannedEndpoints = lib.mkOption {
      type = lib.types.listOf lib.types.str;
      default = [ ];
      description = ''
        Endpoint ids that must never be admitted. None may also be enrolled.
      '';
    };

    maxPeersPerEndpoint = lib.mkOption {
      type = lib.types.ints.between 1 64;
      default = 4;
      description = ''
        Concurrent peers one enrolled endpoint is expected to hold, recorded in
        the admission policy file for `mneme sync doctor`.
      '';
    };

    rateLimitKibPerSec = lib.mkOption {
      type = lib.types.ints.between 1 4194303;
      default = 2048;
      description = ''
        Steady rate, in KiB per second, of bytes the relay reads from each
        client; bursts may reach twice this. The ceiling is the relay's `u32`
        bytes-per-second limit.
      '';
    };

    openFirewall = lib.mkOption {
      type = lib.types.bool;
      default = false;
      description = "Open the listen ports in the firewall.";
    };
  };

  config = lib.mkIf cfg.enable {
    assertions = [
      {
        assertion = lib.all isEndpointId (cfg.enrolledEndpoints ++ cfg.bannedEndpoints);
        message = "services.mneme.irohRelay: every endpoint id must be 64 hex digits.";
      }
      {
        assertion = overlap == [ ];
        message = "services.mneme.irohRelay: endpoints both enrolled and banned: ${lib.concatStringsSep ", " overlap}.";
      }
      {
        assertion = allowlist != [ ];
        message = "services.mneme.irohRelay: no enrolled endpoint remains admitted.";
      }
      {
        assertion = (cfg.tlsCertFile == null) == (cfg.tlsKeyFile == null);
        message = "services.mneme.irohRelay: set tlsCertFile and tlsKeyFile together.";
      }
      {
        assertion = lib.all (file: file == null || lib.hasPrefix "/" file) [
          cfg.tlsCertFile
          cfg.tlsKeyFile
        ];
        message = "services.mneme.irohRelay: tlsCertFile and tlsKeyFile must be absolute paths.";
      }
      {
        assertion = isListenAddr cfg.listenAddr;
        message = "services.mneme.irohRelay: listenAddr must be IP:PORT with a port from 1024 to 65535.";
      }
      {
        assertion = !tls || (isListenAddr cfg.httpListenAddr && cfg.httpListenAddr != cfg.listenAddr);
        message = "services.mneme.irohRelay: httpListenAddr must be a distinct IP:PORT with a port from 1024 to 65535.";
      }
    ];

    environment.etc."mneme/iroh-relay-admission.json".source = admissionPolicy;

    networking.firewall.allowedTCPPorts = lib.mkIf cfg.openFirewall listenPorts;

    systemd.services.${unit} = {
      description = "Key-admitted Iroh relay for Mneme sync";
      wantedBy = [ "multi-user.target" ];
      after = [ "network-online.target" ];
      wants = [ "network-online.target" ];
      serviceConfig = {
        ExecStart = relayCommand;
        Restart = "on-failure";
        RestartSec = 5;
        LoadCredential = lib.optionals tls [
          "cert:${cfg.tlsCertFile}"
          "key:${cfg.tlsKeyFile}"
        ];
        DynamicUser = true;
        User = unit;
        Group = unit;
        UMask = "0077";
        NoNewPrivileges = true;
        PrivateTmp = true;
        PrivateDevices = true;
        ProtectSystem = "strict";
        ProtectHome = true;
        ProtectHostname = true;
        ProtectClock = true;
        ProtectKernelTunables = true;
        ProtectKernelModules = true;
        ProtectKernelLogs = true;
        ProtectControlGroups = true;
        ProtectProc = "invisible";
        ProcSubset = "pid";
        RestrictAddressFamilies = [
          "AF_INET"
          "AF_INET6"
          "AF_UNIX"
        ];
        RestrictNamespaces = true;
        RestrictRealtime = true;
        RestrictSUIDSGID = true;
        LockPersonality = true;
        MemoryDenyWriteExecute = true;
        SystemCallArchitectures = "native";
        SystemCallFilter = [
          "@system-service"
          "~@privileged"
        ];
        CapabilityBoundingSet = "";
        AmbientCapabilities = "";
        LimitNOFILE = 65536;
        TasksMax = 512;
      };
    };
  };
}
