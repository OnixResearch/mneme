# NixOS module: a Mneme Aspen relay paired with incremental relation curation.
#
# `mneme-aspen-relay.service` serves one workspace over a Unix socket with
# `mneme exchange aspen-serve` (signed exchange envelope plus the bounded
# `mneme.aspen-query-rpc.v1` recall, Datalog, curator, and barrier RPC).
# `mneme-aspen-curator.timer` periodically asks that relay to dispatch
# `mneme memory discover-relations` for each curated scope; the relay runs it
# only when the workspace revision moved past the last curated revision, so an
# idle workspace is never re-curated and curation only ever commits proposed
# records.
#
# Usage, from a flake that has this repository as input `mneme`:
#
#   imports = [ "${mneme}/packaging/nixos/aspen-curator.nix" ];
#   services.mneme.aspenCurator = {
#     enable = true;
#     package = mneme.packages.${pkgs.system}.default;
#     allowedScopes = [ "project:lab" ];
#     authorities = [ "ucan:lab-curator" ];
#   };
#
# Authority references are allowlist entries, not secrets: they are visible in
# the unit command line. Bind them to Basalt/UCAN grants in the Aspen node that
# fronts this socket; this module never exposes the socket beyond the host.
{
  config,
  lib,
  pkgs,
  ...
}:
let
  cfg = config.services.mneme.aspenCurator;
  user = "mneme-aspen";
  mneme = "${cfg.package}/bin/mneme";
  scopeFlags = lib.concatMapStringsSep " " (scope: "--allowed-scope ${lib.escapeShellArg scope}");
  authorityFlags = lib.concatMapStringsSep " " (
    authority: "--authority ${lib.escapeShellArg authority}"
  );
  curatorAuthority = lib.head cfg.authorities;
  hardening = {
    DynamicUser = true;
    User = user;
    Group = user;
    UMask = "0077";
    NoNewPrivileges = true;
    PrivateTmp = true;
    PrivateDevices = true;
    PrivateNetwork = true;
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
    RestrictAddressFamilies = [ "AF_UNIX" ];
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
    MemoryMax = cfg.memoryMax;
    CPUQuota = cfg.cpuQuota;
    TasksMax = 64;
    StateDirectory = "mneme-aspen";
    StateDirectoryMode = "0700";
  };
in
{
  options.services.mneme.aspenCurator = {
    enable = lib.mkEnableOption "the Mneme Aspen relay with incremental relation curation";

    package = lib.mkOption {
      type = lib.types.package;
      description = "Mneme package providing `bin/mneme`, e.g. `mneme.packages.\${system}.default`.";
    };

    workspace = lib.mkOption {
      type = lib.types.str;
      default = "/var/lib/mneme-aspen/workspace";
      description = ''
        Workspace the relay answers queries from and curates. It must live under
        `/var/lib/mneme-aspen` (the service's private state directory); it is
        initialized on first start when absent.
      '';
    };

    store = lib.mkOption {
      type = lib.types.str;
      default = "/var/lib/mneme-aspen/store";
      description = "Directory store for exchanged signed bundles, chunks, and relay barrier state.";
    };

    socket = lib.mkOption {
      type = lib.types.str;
      default = "/run/mneme-aspen/aspen.sock";
      description = "Unix socket the relay listens on (inside the service's runtime directory).";
    };

    allowedScopes = lib.mkOption {
      type = lib.types.nonEmptyListOf lib.types.str;
      example = [ "project:lab" ];
      description = "Scopes (`class:local`) a request may name; nothing outside them is served.";
    };

    authorities = lib.mkOption {
      type = lib.types.nonEmptyListOf lib.types.str;
      example = [ "ucan:lab-curator" ];
      description = ''
        Authority references every request must carry. The first one is the
        reference the curator timer presents.
      '';
    };

    curatedScopes = lib.mkOption {
      type = lib.types.listOf lib.types.str;
      default = cfg.allowedScopes;
      defaultText = lib.literalExpression "config.services.mneme.aspenCurator.allowedScopes";
      description = "Scopes the curator timer dispatches; each must be in `allowedScopes`.";
    };

    interval = lib.mkOption {
      type = lib.types.str;
      default = "15min";
      description = "Delay between curator dispatches (`OnUnitActiveSec=`).";
    };

    curatorTimeoutMs = lib.mkOption {
      type = lib.types.ints.between 1 120000;
      default = 60000;
      description = "Hard deadline for one curation run, in milliseconds.";
    };

    memoryMax = lib.mkOption {
      type = lib.types.str;
      default = "1G";
      description = "`MemoryMax=` for the relay and curator units.";
    };

    cpuQuota = lib.mkOption {
      type = lib.types.str;
      default = "50%";
      description = "`CPUQuota=` for the relay and curator units.";
    };
  };

  config = lib.mkIf cfg.enable {
    assertions = [
      {
        assertion = lib.all (scope: lib.elem scope cfg.allowedScopes) cfg.curatedScopes;
        message = "services.mneme.aspenCurator.curatedScopes must be a subset of allowedScopes";
      }
      {
        assertion =
          lib.hasPrefix "/var/lib/mneme-aspen/" cfg.workspace
          && lib.hasPrefix "/var/lib/mneme-aspen/" cfg.store;
        message = "services.mneme.aspenCurator workspace and store must live under /var/lib/mneme-aspen";
      }
      {
        assertion = lib.hasPrefix "/run/mneme-aspen/" cfg.socket;
        message = "services.mneme.aspenCurator.socket must live under /run/mneme-aspen";
      }
    ];

    systemd.services.mneme-aspen-relay = {
      description = "Mneme Aspen relay (exchange envelope and query RPC)";
      wantedBy = [ "multi-user.target" ];
      serviceConfig = hardening // {
        Type = "simple";
        RuntimeDirectory = "mneme-aspen";
        RuntimeDirectoryMode = "0750";
        ExecStartPre = pkgs.writeShellScript "mneme-aspen-init" ''
          set -eu
          if [ ! -e ${lib.escapeShellArg cfg.workspace} ]; then
            ${mneme} workspace init ${lib.escapeShellArg cfg.workspace} > /dev/null
          fi
          mkdir -p ${lib.escapeShellArg cfg.store}
        '';
        ExecStart = lib.concatStringsSep " " [
          mneme
          "exchange aspen-serve"
          "--socket ${lib.escapeShellArg cfg.socket}"
          "--store ${lib.escapeShellArg cfg.store}"
          "--workspace ${lib.escapeShellArg cfg.workspace}"
          (scopeFlags cfg.allowedScopes)
          (authorityFlags cfg.authorities)
        ];
        Restart = "on-failure";
        RestartSec = "5s";
      };
    };

    systemd.services.mneme-aspen-curator = {
      description = "Mneme incremental relation curation via the Aspen relay";
      requires = [ "mneme-aspen-relay.service" ];
      after = [ "mneme-aspen-relay.service" ];
      serviceConfig = hardening // {
        Type = "oneshot";
        ExecStart = map (
          scope:
          lib.concatStringsSep " " [
            mneme
            "exchange aspen-curate"
            "--socket ${lib.escapeShellArg cfg.socket}"
            "--scope ${lib.escapeShellArg scope}"
            "--authority-ref ${lib.escapeShellArg curatorAuthority}"
            "--timeout-ms ${toString cfg.curatorTimeoutMs}"
          ]
        ) cfg.curatedScopes;
      };
    };

    systemd.timers.mneme-aspen-curator = {
      description = "Periodic Mneme relation curation";
      wantedBy = [ "timers.target" ];
      timerConfig = {
        OnBootSec = "5min";
        OnUnitActiveSec = cfg.interval;
        RandomizedDelaySec = "1min";
        Persistent = true;
      };
    };
  };
}
