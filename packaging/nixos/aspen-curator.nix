# NixOS module: a Mneme Aspen relay paired with incremental relation curation.
#
# `mneme-aspen-relay.service` serves one workspace over a Unix socket with
# `mneme exchange aspen-serve` (signed exchange envelope plus the bounded
# `mneme.aspen-query-rpc.v1` recall, Datalog, curator, and barrier RPC).
# `mneme-aspen-curator.timer` periodically asks that relay to dispatch
# `mneme memory discover-relations` for each curated scope; the relay runs it
# only when the workspace revision moved past the last curated revision, pinned
# to that revision, so an idle workspace is never re-curated and curation only
# ever commits proposed records. With no curated scopes neither the curator
# service nor its timer is defined.
#
# Usage, from a flake that has this repository as input `mneme`:
#
#   imports = [ "${mneme}/packaging/nixos/aspen-curator.nix" ];
#   services.mneme.aspenCurator = {
#     enable = true;
#     package = mneme.packages.${pkgs.system}.default;
#     grants = [
#       { authorityRef = "ucan:lab-curator"; operations = [ "curate" ]; scopes = [ "project:lab" ]; }
#       { authorityRef = "ucan:lab-reader"; uid = 991; operations = [ "query" "pull" ]; scopes = [ "project:lab" ]; }
#     ];
#     # uid 991 must be able to reach the socket: make it a member of this group.
#     socketGroup = "mneme-aspen-clients";
#     curatorAuthority = "ucan:lab-curator";
#     curatedScopes = [ "project:lab" ];
#   };
#
# Authority references are public names, not secrets: the relay binds each one
# to the peer's kernel-reported user id (`uid`, where "relay" is the relay's
# own dynamic user, which the curator unit shares), and to explicit operations
# and scopes. Bind them to Basalt/UCAN grants in the Aspen node that fronts this
# socket; this module never exposes the socket beyond the host.
#
# Socket reachability: the units run with `UMask=0077` in a private runtime
# directory, so by default only the relay's own (dynamic) user can connect.
# A grant naming a numeric `uid` is reachable only when `socketGroup` is set:
# the relay then hands the runtime directory (search only, `0710`) and the
# socket (`0660`) to that group, whose members are the users allowed to
# connect. Connecting is not authority: every request is still checked
# against the peer's `SO_PEERCRED` uid and its grant.
#
# The relay store is initialized exactly once, by `mneme exchange
# aspen-init-store`, and only when the store directory does not exist yet.
# If the directory exists but its relay state is gone, the relay refuses to
# start rather than re-initializing and forgetting its barriers; recover by
# restoring the store from backup, or deliberately move it aside so it is
# re-initialized empty and re-push from every device.
{
  config,
  lib,
  pkgs,
  utils,
  ...
}:
let
  cfg = config.services.mneme.aspenCurator;
  stateRoot = "/var/lib/mneme-aspen";
  runtimeRoot = "/run/mneme-aspen";
  mneme = "${cfg.package}/bin/mneme";

  # One normalized path component: no `.`/`..`, no empty segment, no separator.
  component = "[A-Za-z0-9_-][A-Za-z0-9._-]*";
  isBelow = root: path: builtins.match "${lib.escapeRegex root}(/${component})+" path != null;
  isDisjoint =
    left: right: left != right && !(lib.hasPrefix "${left}/" right) && !(lib.hasPrefix "${right}/" left);

  operationNames = [
    "put-bundle"
    "put-chunk"
    "list-bundles"
    "get-bundle"
    "get-chunk"
    "recall-lexical"
    "query-datalog"
    "dispatch-curator"
    "put-barrier"
    "get-barrier"
    "push"
    "pull"
    "query"
    "curate"
    "barrier"
  ];
  # Grant fields are joined with `;` and `,`, so neither may appear in them.
  isGrantText = text: builtins.match "[^;,[:cntrl:]]+" text != null;
  isScope = scope: builtins.match "[a-z]+:[^;,[:cntrl:]]+" scope != null;
  isDevice = device: builtins.match "[A-Za-z0-9_-][A-Za-z0-9._-]{0,127}" device != null;
  isPublicKey = key: builtins.match "[0-9a-fA-F]{64}" key != null;

  grantSpec =
    grant:
    lib.concatStringsSep ";" [
      "ref=${grant.authorityRef}"
      "uid=${toString grant.uid}"
      "ops=${lib.concatStringsSep "," grant.operations}"
      "scopes=${lib.concatStringsSep "," grant.scopes}"
    ];
  grantIsValid =
    grant:
    isGrantText grant.authorityRef
    && lib.all (operation: lib.elem operation operationNames) grant.operations
    && lib.all isScope grant.scopes;

  # systemd command lines are not shell: quote and escape each argument for
  # systemd, including literal `%` specifiers and `$` expansions.
  relayCommand = utils.escapeSystemdExecArgs (
    [
      mneme
      "exchange"
      "aspen-serve"
      "--socket"
      cfg.socket
      "--store"
      cfg.store
      "--workspace"
      cfg.workspace
    ]
    ++ lib.concatMap (grant: [
      "--grant"
      (grantSpec grant)
    ]) cfg.grants
    ++ lib.concatLists (
      lib.mapAttrsToList (device: key: [
        "--trusted-peer"
        "${device}=${key}"
      ]) cfg.trustedPeers
    )
    ++ lib.optional cfg.legacyUnauthenticatedExchange "--legacy-unauthenticated-exchange"
  );
  curatorCommand =
    scope:
    utils.escapeSystemdExecArgs [
      mneme
      "exchange"
      "aspen-curate"
      "--socket"
      cfg.socket
      "--scope"
      scope
      "--authority-ref"
      cfg.curatorAuthority
      "--timeout-ms"
      (toString cfg.curatorTimeoutMs)
    ];

  curating = cfg.curatedScopes != [ ];
  curatorGrant = lib.findFirst (
    grant: grant.authorityRef == cfg.curatorAuthority
  ) null cfg.grants;
  curatorGrantCovers =
    curatorGrant != null
    && curatorGrant.uid == "relay"
    && (lib.elem "curate" curatorGrant.operations || lib.elem "dispatch-curator" curatorGrant.operations)
    && lib.all (scope: lib.elem scope curatorGrant.scopes) cfg.curatedScopes;
  foreignUidGrants = lib.any (grant: grant.uid != "relay") cfg.grants;

  coreutils = "${pkgs.coreutils}/bin";
  # Hand the socket to `socketGroup` once the relay has bound it.
  shareSocket = pkgs.writeShellScript "mneme-aspen-share-socket" ''
    set -eu
    socket=${lib.escapeShellArg cfg.socket}
    tries=0
    while [ ! -S "$socket" ]; do
      tries=$((tries + 1))
      if [ "$tries" -gt 300 ]; then
        echo "mneme-aspen: socket $socket did not appear" >&2
        exit 1
      fi
      ${coreutils}/sleep 0.1
    done
    ${coreutils}/chgrp ${lib.escapeShellArg (toString cfg.socketGroup)} ${lib.escapeShellArg runtimeRoot} "$socket"
    ${coreutils}/chmod 0710 ${lib.escapeShellArg runtimeRoot}
    ${coreutils}/chmod 0660 "$socket"
  '';

  hardening = {
    DynamicUser = true;
    User = "mneme-aspen";
    Group = "mneme-aspen";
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
      default = "${stateRoot}/workspace";
      description = ''
        Workspace the relay answers queries from and curates: a normalized path
        strictly below `${stateRoot}` (the service's private state directory),
        disjoint from `store`. It is initialized on first start when absent.
      '';
    };

    store = lib.mkOption {
      type = lib.types.str;
      default = "${stateRoot}/store";
      description = ''
        Relay store for exchanged bundles, chunks, and barrier state: a
        normalized path strictly below `${stateRoot}`, disjoint from `workspace`.
      '';
    };

    socket = lib.mkOption {
      type = lib.types.str;
      default = "${runtimeRoot}/aspen.sock";
      description = "Unix socket the relay listens on: a normalized path strictly below `${runtimeRoot}`.";
    };

    grants = lib.mkOption {
      type = lib.types.listOf (
        lib.types.submodule {
          options = {
            authorityRef = lib.mkOption {
              type = lib.types.str;
              description = "The authority reference a request presents (no `;` or `,`).";
            };
            uid = lib.mkOption {
              type = lib.types.either (lib.types.enum [ "relay" ]) lib.types.ints.unsigned;
              default = "relay";
              description = ''
                The peer user id this reference is bound to (checked with
                `SO_PEERCRED`); `"relay"` is the relay's own dynamic user, which
                the curator unit shares.
              '';
            };
            operations = lib.mkOption {
              type = lib.types.nonEmptyListOf lib.types.str;
              example = [
                "query"
                "pull"
              ];
              description = ''
                Operations granted: names (`recall-lexical`, `put-barrier`, …) or the
                groups `push`, `pull`, `query`, `curate`, `barrier`.
              '';
            };
            scopes = lib.mkOption {
              type = lib.types.nonEmptyListOf lib.types.str;
              example = [ "project:lab" ];
              description = "Scopes (`class:local`) the reference may name or read.";
            };
          };
        }
      );
      default = [ ];
      description = "Grants binding authority references to peer users, operations, and scopes.";
    };

    trustedPeers = lib.mkOption {
      type = lib.types.attrsOf lib.types.str;
      default = { };
      example = {
        node-a = "<64 hex digits>";
      };
      description = ''
        Exchange public keys by device. Bundle manifests from these devices are
        verified; once a barrier is recorded only verified bundles are served.
      '';
    };

    legacyUnauthenticatedExchange = lib.mkOption {
      type = lib.types.bool;
      default = false;
      description = ''
        Admit exchange operations that present no authority reference, from any
        local peer able to reach the socket, for every scope. Query RPC is never
        admitted this way.
      '';
    };

    socketGroup = lib.mkOption {
      type = lib.types.nullOr lib.types.str;
      default = null;
      example = "mneme-aspen-clients";
      description = ''
        Group whose members may connect to the relay socket. Unset (the
        default), only the relay's own user can connect, so every grant must
        use `uid = "relay"`. Set, the relay joins this group and gives it
        search access to the runtime directory and read/write access to the
        socket; grants still bind each request to the peer's uid.
      '';
    };

    curatorAuthority = lib.mkOption {
      type = lib.types.nullOr lib.types.str;
      default = null;
      description = ''
        The authority reference the curator timer presents; it must name a grant
        with `uid = "relay"`, the `curate` operation, and every curated scope.
      '';
    };

    curatedScopes = lib.mkOption {
      type = lib.types.listOf lib.types.str;
      default = [ ];
      description = "Scopes the curator timer dispatches; empty defines no curator unit or timer.";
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

  config = lib.mkIf cfg.enable (
    lib.mkMerge [
      {
        assertions = [
          {
            assertion = isBelow stateRoot cfg.workspace && isBelow stateRoot cfg.store;
            message = "services.mneme.aspenCurator workspace and store must be normalized paths strictly below ${stateRoot}";
          }
          {
            assertion = isDisjoint cfg.workspace cfg.store;
            message = "services.mneme.aspenCurator workspace and store must be disjoint (neither may contain the other)";
          }
          {
            assertion = isBelow runtimeRoot cfg.socket;
            message = "services.mneme.aspenCurator.socket must be a normalized path strictly below ${runtimeRoot}";
          }
          {
            assertion = cfg.grants != [ ] || cfg.legacyUnauthenticatedExchange;
            message = "services.mneme.aspenCurator needs at least one grant (or legacyUnauthenticatedExchange)";
          }
          {
            assertion = lib.all grantIsValid cfg.grants;
            message = "services.mneme.aspenCurator.grants: references must be printable without ';' or ',', operations known, scopes class:local";
          }
          {
            assertion = lib.allUnique (map (grant: grant.authorityRef) cfg.grants);
            message = "services.mneme.aspenCurator.grants: each authorityRef may be granted once";
          }
          {
            assertion = lib.all (device: isDevice device && isPublicKey cfg.trustedPeers.${device}) (
              lib.attrNames cfg.trustedPeers
            );
            message = "services.mneme.aspenCurator.trustedPeers maps device identifiers to 64-hex-digit public keys";
          }
          {
            assertion = !curating || (cfg.curatorAuthority != null && curatorGrantCovers);
            message = "services.mneme.aspenCurator.curatorAuthority must name a uid = \"relay\" grant with the curate operation over every curated scope";
          }
          {
            assertion = !foreignUidGrants || cfg.socketGroup != null;
            message = "services.mneme.aspenCurator: a grant with a numeric uid is unreachable under the private socket defaults; set socketGroup and add that user to the group";
          }
          {
            assertion = cfg.socketGroup == null || isGrantText cfg.socketGroup;
            message = "services.mneme.aspenCurator.socketGroup must be a plain group name";
          }
        ];

        systemd.services.mneme-aspen-relay = {
          description = "Mneme Aspen relay (exchange envelope and query RPC)";
          wantedBy = [ "multi-user.target" ];
          serviceConfig =
            hardening
            // {
              Type = "simple";
              RuntimeDirectory = "mneme-aspen";
              RuntimeDirectoryMode = "0700";
              # A shell script, so its arguments are shell-escaped; the unit
              # line names only the script's store path. The relay store is
              # initialized only when its directory does not exist at all.
              ExecStartPre = pkgs.writeShellScript "mneme-aspen-init" ''
                set -eu
                if [ ! -e ${lib.escapeShellArg cfg.workspace} ]; then
                  ${lib.escapeShellArg mneme} workspace init ${lib.escapeShellArg cfg.workspace} > /dev/null
                fi
                if [ ! -e ${lib.escapeShellArg cfg.store} ]; then
                  ${lib.escapeShellArg mneme} exchange aspen-init-store --store ${lib.escapeShellArg cfg.store} > /dev/null
                fi
              '';
              ExecStart = relayCommand;
              Restart = "on-failure";
              RestartSec = "5s";
            }
            // lib.optionalAttrs (cfg.socketGroup != null) {
              SupplementaryGroups = [ cfg.socketGroup ];
              ExecStartPost = shareSocket;
            };
        };
      }
      (lib.mkIf curating {
        systemd.services.mneme-aspen-curator = {
          description = "Mneme incremental relation curation via the Aspen relay";
          requires = [ "mneme-aspen-relay.service" ];
          after = [ "mneme-aspen-relay.service" ];
          serviceConfig = hardening // {
            Type = "oneshot";
            ExecStart = map curatorCommand cfg.curatedScopes;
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
      })
    ]
  );
}
