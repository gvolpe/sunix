# Run with: nix eval --json --file tests/tack-override.nix
let
  apply = import ../src/tack_override.nix;
  load = outPath: inputs:
    let
      outputs = (import (outPath + "/flake.nix")).outputs (inputs // { self = result; });
      result = outputs // { inherit outPath inputs outputs; };
    in result;
  tack = load ./fixtures/tack {};
  parent = child: load ./fixtures/tack-parent { nix-config = child; };
  run = flake: inputPath: attributePath: apply {
    inherit flake inputPath attributePath;
    replacement.version = "new";
  };
  fails = value: !(builtins.tryEval value).success;
in
assert run tack [ "nixpkgs" ] [ "fromSelf" ] == "new";
assert run (parent tack) [ "nix-config" "nixpkgs" ] [ "fromSelf" ] == "new";
assert run (parent (parent tack)) [ "nix-config" "nix-config" "nixpkgs" ] [ "fromSelf" ] == "new";
assert run (parent tack) [ "nix-config" "nixpkgs" ] [ "source" ] == ./fixtures/tack;
assert run (parent tack) [ "nix-config" "nixpkgs" ] [ "untouched" ] == "preserved";
assert fails (run tack [ "missing" ] [ "version" ]);
assert fails (run (parent tack) [ "missing" "nixpkgs" ] [ "version" ]);
assert fails (run (parent tack) [ "nixpkgs" ] [ "version" ]);
true
