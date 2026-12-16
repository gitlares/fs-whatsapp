self:
{
  config,
  lib,
  pkgs,
  ...
}:
let
  cfg = config.programs.fs-whats;
  json = pkgs.formats.json { };
  # paths.rs: ProjectDirs::from("me", "paolino", "fs-whats").
  configDir =
    if pkgs.stdenv.hostPlatform.isDarwin then
      "${config.home.homeDirectory}/Library/Application Support/me.paolino.fs-whats"
    else
      "${config.xdg.configHome}/fs-whats";
  declared = json.generate "fs-whats-settings.json" cfg.settings;
  jq = lib.getExe pkgs.jq;
  readSecret = key: path: ''
    if [[ -r ${lib.escapeShellArg path} ]]; then
      fs-whatsSecrets+=(--rawfile ${lib.escapeShellArg key} ${lib.escapeShellArg path})
    else
      warnEcho ${lib.escapeShellArg "FS Whats: cannot read ${path}, keeping the current ${key}"}
    fi
  '';
in
{
  options.programs.fs-whats = {
    enable = lib.mkEnableOption "FS Whats, a native WhatsApp client";

    package = lib.mkOption {
      type = lib.types.package;
      default = self.packages.${pkgs.stdenv.hostPlatform.system}.default;
      defaultText = lib.literalExpression "fs-whats.packages.\${pkgs.stdenv.hostPlatform.system}.default";
      description = "The FS Whats package to install.";
    };

    settings = lib.mkOption {
      type = lib.types.attrsOf json.type;
      default = { };
      example = lib.literalExpression ''
        {
          check_for_updates = false;
          message_sound = "none";
          theme = "dark";
        }
      '';
      description = ''
        Keys merged into FS Whats's `settings.json` on every activation. Keys
        left out keep whatever the app last saved, so window geometry, recent
        emoji and the lock verifiers survive. A key declared here is reset on
        the next activation if it is changed in the app. Per-account preferences
        such as read receipts live in each account's own file and cannot be
        declared here. Restart FS Whats after
        activation: it reads the file at start, and its next save writes back
        the values it holds in memory.

        Values are copied to the Nix store, which every local user can read.
        Give secrets, such as proxy credentials or `giphy_key`, through
        {option}`programs.fs-whats.secretFiles` instead.
      '';
    };

    secretFiles = lib.mkOption {
      type = lib.types.attrsOf lib.types.str;
      default = { };
      example = lib.literalExpression ''
        {
          proxy = config.sops.secrets.fs-whats-proxy.path;
        }
      '';
      description = ''
        Keys of `settings.json` whose string values are read at activation from
        these files, for example secrets decrypted by sops-nix or agenix, so
        they never enter the Nix store. Give each path as a string: a Nix path
        literal would be copied to the store. A trailing newline is dropped. A
        file that cannot be read leaves that key as it is, with a warning; a
        secret manager that decrypts after activation fills it on the next
        activation.
      '';
    };
  };

  config = lib.mkIf cfg.enable {
    assertions = [
      {
        assertion = builtins.all (key: !(cfg.settings ? ${key})) (builtins.attrNames cfg.secretFiles);
        message = "programs.fs-whats: a key cannot be in both settings and secretFiles.";
      }
    ];

    home.packages = [ cfg.package ];

    # settings.json cannot be a store symlink: the app replaces it whole on
    # every change and keeps its own state in it.
    home.activation.fs-whatsSettings = lib.mkIf (cfg.settings != { } || cfg.secretFiles != { }) (
      lib.hm.dag.entryAfter [ "writeBoundary" ] ''
        fs-whatsDir=${lib.escapeShellArg configDir}
        fs-whatsFile="$fs-whatsDir/settings.json"
        run mkdir -p -m 700 "$fs-whatsDir"
        if [[ ! -e "$fs-whatsFile" ]]; then
          # A file without a version is migrated as one from older releases,
          # which would replace an explicit beige or black wallpaper.
          fs-whatsBase='{"version":1}'
        elif fs-whatsBase=$(${jq} -ce objects "$fs-whatsFile" 2>/dev/null); then
          :
        else
          warnEcho "FS Whats: $fs-whatsFile is not a JSON object, leaving it unchanged"
          fs-whatsBase=
        fi
        if [[ -z "$fs-whatsBase" ]]; then
          :
        elif [[ -v DRY_RUN ]]; then
          echo "Would merge ${declared} into $fs-whatsFile"
        else
          fs-whatsSecrets=()
          ${lib.concatStrings (lib.mapAttrsToList readSecret cfg.secretFiles)}
          fs-whatsTmp=$(mktemp "$fs-whatsDir/.settings.json.XXXXXX")
          ${jq} --slurpfile __fs-whatsDeclared ${declared} "''${fs-whatsSecrets[@]}" \
            '. * $__fs-whatsDeclared[0] * ($ARGS.named | del(.__fs-whatsDeclared) | map_values(rtrimstr("\n")))' \
            <<< "$fs-whatsBase" > "$fs-whatsTmp"
          chmod 600 "$fs-whatsTmp"
          mv "$fs-whatsTmp" "$fs-whatsFile"
        fi
        unset fs-whatsDir fs-whatsFile fs-whatsBase fs-whatsSecrets fs-whatsTmp
      ''
    );
  };
}
