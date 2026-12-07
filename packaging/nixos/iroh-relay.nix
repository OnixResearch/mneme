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
#
# Every endpoint id must be the 64-hex-digit encoding of a point on
# Edwards25519, as `mneme sync identity` prints it: evaluation checks the
# form, and building the admission file checks the point, so the relay is
# never given an id `mneme sync doctor` would refuse. The serialized policy
# must also fit the 256 KiB doctor reads.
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

  # `iroh-relay` listens on an IPv4 `a.b.c.d:port` or a bracketed IPv6
  # `[addr]:port`, parsed by Rust's `SocketAddr`. These helpers accept only
  # what that parser accepts, canonicalise it for comparison, and return
  # `null` instead of throwing so assertions can reject any input.

  # Leading zeros are ambiguous (`lib.toInt` reads them as octal) and are not
  # valid JSON, so strip them before parsing a decimal integer. Only a port
  # may carry them; Rust rejects them in an IPv4 octet.
  decimalValue =
    text:
    let
      digits = builtins.head (builtins.match "0*(.*)" text);
    in
    if digits == "" then 0 else builtins.fromJSON digits;

  # Dotted quad -> [ a b c d ] with every octet 0..=255, or null. As in
  # Rust's `Ipv4Addr`, an octet has no leading zero: `127.000.0.1` and
  # `010.0.0.1` are refused.
  ipv4Octets =
    text:
    let
      parts = lib.splitString "." text;
      decodable = lib.all (part: builtins.match "0|[1-9][0-9]{0,2}" part != null) parts;
      octets = map decimalValue parts;
    in
    if lib.length parts != 4 || !decodable then
      null
    else if lib.all (octet: octet <= 255) octets then
      octets
    else
      null;

  hexAlphabet = "0123456789abcdef";
  hexDigits = lib.listToAttrs (
    lib.imap0 (value: digit: lib.nameValuePair digit value) (lib.stringToCharacters hexAlphabet)
  );
  # A canonical (lowercase) hex group -> its value.
  hexValue = text: lib.foldl' (acc: digit: acc * 16 + hexDigits.${digit}) 0 (lib.stringToCharacters text);
  hexByte =
    value:
    let
      high = builtins.div value 16;
    in
    "${builtins.substring high 1 hexAlphabet}${builtins.substring (value - high * 16) 1 hexAlphabet}";
  hex16 =
    value:
    let
      high = builtins.div value 256;
    in
    "${hexByte high}${hexByte (value - high * 256)}";

  # A `[0-9a-fA-F]{1,4}` group -> lowercase hex without leading zeros.
  canonicalGroup =
    text:
    let
      digits = builtins.match "0*(.+)" (lib.toLower text);
    in
    if digits == null then null else builtins.head digits;

  isHexGroup = text: builtins.match "[0-9a-fA-F]{1,4}" text != null;

  # One colon-separated IPv6 token: a hex group, or a dotted quad that stands
  # for the address's last 32 bits.
  ipv6Token =
    token:
    if builtins.match "[0-9]+[.][0-9]+[.][0-9]+[.][0-9]+" token != null then
      let
        octets = ipv4Octets token;
      in
      if octets == null then
        null
      else
        {
          groups = [
            (canonicalGroup (hex16 (builtins.elemAt octets 0 * 256 + builtins.elemAt octets 1)))
            (canonicalGroup (hex16 (builtins.elemAt octets 2 * 256 + builtins.elemAt octets 3)))
          ];
          dotted = true;
        }
    else if isHexGroup token then
      {
        groups = [ (canonicalGroup token) ];
        dotted = false;
      }
    else
      null;

  # Groups on one side of `::`. A dotted tail belongs to the end of the whole
  # address, so `dottedAllowed` is false on the left of a compression.
  ipv6Side =
    text: dottedAllowed:
    if text == "" then
      [ ]
    else
      let
        parsed = map ipv6Token (lib.splitString ":" text);
        dotted = lib.filter (token: token != null && token.dotted) parsed;
      in
      if lib.any (token: token == null) parsed then
        null
      else if
        dotted != [ ] && (!dottedAllowed || lib.length dotted != 1 || !(lib.last parsed).dotted)
      then
        null
      else
        lib.concatMap (token: token.groups) parsed;

  # IPv6 text -> its eight canonical groups (`::` fills with "0"), or null.
  ipv6Groups =
    text:
    let
      halves = lib.splitString "::" text;
    in
    if lib.length halves > 2 then
      null
    else if lib.length halves == 1 then
      let
        groups = ipv6Side text true;
      in
      if groups == null || lib.length groups != 8 then null else groups
    else
      let
        left = ipv6Side (builtins.head halves) false;
        right = ipv6Side (builtins.elemAt halves 1) true;
        missing = 8 - lib.length left - lib.length right;
      in
      if left == null || right == null then
        null
      else if missing < 1 then
        null
      else
        left ++ lib.genList (_: "0") missing ++ right;

  # Parsed host: its address family, canonical text, and whether it is the
  # family's unspecified address, which receives every address of that
  # family on its port.
  ipv4OfOctets = octets: {
    family = "ipv4";
    host = lib.concatMapStringsSep "." toString octets;
    wildcard = lib.all (octet: octet == 0) octets;
  };

  ipv4Host =
    text:
    let
      octets = ipv4Octets text;
    in
    if octets == null then null else ipv4OfOctets octets;

  # An IPv4-mapped IPv6 address (`::ffff:a.b.c.d`) receives that IPv4
  # address's traffic, so it is compared as the IPv4 address.
  ipv6Host =
    text:
    let
      groups = ipv6Groups text;
      mapped = groups != null && lib.take 6 groups == [ "0" "0" "0" "0" "0" "ffff" ];
      high = hexValue (builtins.elemAt groups 6);
      low = hexValue (builtins.elemAt groups 7);
    in
    if groups == null then
      null
    else if mapped then
      ipv4OfOctets [
        (builtins.div high 256)
        (high - builtins.div high 256 * 256)
        (builtins.div low 256)
        (low - builtins.div low 256 * 256)
      ]
    else
      {
        family = "ipv6";
        host = "[${lib.concatStringsSep ":" groups}]";
        wildcard = lib.all (group: group == "0") groups;
      };

  # Socket address -> { family, host, port, wildcard } or null. The host is
  # canonical (IPv6 expanded and lowercased, IPv4-mapped IPv6 as IPv4), so
  # different spellings of one address compare equal.
  socketOf =
    addr:
    let
      bracketed = builtins.match "[[](.*)[]]:([0-9]{1,5})" addr;
      plain = builtins.match "([0-9.]+):([0-9]{1,5})" addr;
      host =
        if bracketed != null then
          ipv6Host (builtins.elemAt bracketed 0)
        else if plain != null then
          ipv4Host (builtins.elemAt plain 0)
        else
          null;
      portText =
        if bracketed != null then
          builtins.elemAt bracketed 1
        else if plain != null then
          builtins.elemAt plain 1
        else
          "0";
      port = decimalValue portText;
    in
    if host == null || port < 1 || port > 65535 then
      null
    else
      {
        inherit (host) family host wildcard;
        inherit port;
      };

  portOf =
    addr:
    let
      socket = socketOf addr;
    in
    if socket == null then 0 else socket.port;
  isListenAddr =
    addr:
    let
      socket = socketOf addr;
    in
    socket != null && socket.port >= 1024 && socket.port <= 65535;

  # The address families a wildcard receives: `0.0.0.0` every IPv4 address,
  # and `[::]`, which Rust binds dual-stack on Linux, every address.
  coveredFamilies =
    socket:
    if !socket.wildcard then
      [ ]
    else if socket.family == "ipv4" then
      [ "ipv4" ]
    else
      [
        "ipv4"
        "ipv6"
      ];

  # Two listen addresses conflict when they share a port and name the same
  # host, or one is a wildcard covering the other's family: `0.0.0.0`
  # conflicts with any IPv4 address and with `[::]`, but not with `[::1]`.
  conflicting =
    a: b:
    let
      socketA = socketOf a;
      socketB = socketOf b;
    in
    socketA != null
    && socketB != null
    && socketA.port == socketB.port
    && (
      socketA.host == socketB.host
      || lib.elem socketB.family (coveredFamilies socketA)
      || lib.elem socketA.family (coveredFamilies socketB)
    );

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

  # The most bytes `mneme sync doctor --admission-policy` reads.
  maxAdmissionPolicyBytes = 262144;
  admissionPolicyJson = builtins.toJSON {
    enrolledEndpoints = enrolled;
    bannedEndpoints = banned;
    maxPeersPerEndpoint = cfg.maxPeersPerEndpoint;
    rateLimitKibPerSec = cfg.rateLimitKibPerSec;
  };

  # Refuses, by field and index, any endpoint id that does not decompress to
  # an Edwards25519 point the way curve25519-dalek's
  # `CompressedEdwardsY::decompress` (behind `iroh::PublicKey`, which
  # `mneme sync doctor` parses ids with) does: y is the low 255 bits, and
  # (y² - 1) / (d·y² + 1) must be a square mod p = 2²⁵⁵ - 19. It also
  # refuses x = 0 with the sign bit set, which RFC 8032 §5.1.3 forbids; those
  # two encodings are small-order points no device key can be.
  endpointIdCheck = pkgs.writeText "mneme-check-endpoint-ids.py" ''
    import json
    import sys

    P = 2**255 - 19
    D = -121665 * pow(121666, P - 2, P) % P


    def is_point(text):
        encoded = bytes.fromhex(text)
        y = int.from_bytes(encoded, "little") & ((1 << 255) - 1)
        negative = encoded[31] >> 7
        u = (y * y - 1) % P
        v = (D * y * y + 1) % P
        x2 = u * pow(v, P - 2, P) % P
        if x2 == 0:
            return negative == 0
        return pow(x2, (P - 1) // 2, P) == 1


    source, target, limit = sys.argv[1], sys.argv[2], int(sys.argv[3])
    with open(source, "rb") as handle:
        raw = handle.read()
    if len(raw) > limit:
        sys.exit(f"admission policy is larger than the {limit}-byte limit")
    policy = json.loads(raw)
    for field in ("enrolledEndpoints", "bannedEndpoints"):
        for index, text in enumerate(policy[field]):
            if len(text) != 64 or not is_point(text):
                sys.exit(f"services.mneme.irohRelay: {field}[{index}] is not an Ed25519 endpoint id")
    with open(target, "wb") as handle:
        handle.write(raw)
  '';

  admissionPolicy =
    pkgs.runCommand "mneme-iroh-relay-admission.json"
      {
        nativeBuildInputs = [ pkgs.python3 ];
        policy = admissionPolicyJson;
        passAsFile = [ "policy" ];
      }
      ''
        python3 ${endpointIdCheck} "$policyPath" "$out" ${toString maxAdmissionPolicyBytes}
      '';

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
        check; unused without TLS. Unprivileged port, distinct from
        `listenAddr`: a wildcard address (`0.0.0.0`, `[::]`) overlaps every
        address on its port.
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
        assertion = builtins.stringLength admissionPolicyJson <= maxAdmissionPolicyBytes;
        message = "services.mneme.irohRelay: the admission policy exceeds the ${toString maxAdmissionPolicyBytes} bytes `mneme sync doctor` reads; enroll or ban fewer endpoints.";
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
        assertion =
          !tls || (isListenAddr cfg.httpListenAddr && !(conflicting cfg.listenAddr cfg.httpListenAddr));
        message = "services.mneme.irohRelay: httpListenAddr must be a distinct IP:PORT with a port from 1024 to 65535.";
      }
    ];

    # `mode` makes NixOS install a root-owned regular copy instead of a
    # symlink into the store, so `mneme sync doctor --admission-policy`,
    # which refuses to follow a symlink, can read it.
    environment.etc."mneme/iroh-relay-admission.json" = {
      source = admissionPolicy;
      mode = "0644";
    };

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
