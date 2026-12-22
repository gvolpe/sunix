# Re-evaluate the selected flake and its ancestors without modifying source pins.
# inputPath traverses ordinary flake inputs; its last component is a Tack pin.
{ flake, inputPath, replacement, attributePath }:
let
  recompose = original: inputs: extra:
    let
      definition = import (original.outPath + "/flake.nix");
      outputs = definition.outputs (inputs // extra // { self = result; });
      result = original // outputs // { inherit inputs outputs; };
    in result;

  override = original: path:
    let
      name = builtins.head path;
      rest = builtins.tail path;
      lockPath = original.outPath + "/.tack/pins.lock.json";
    in
    if rest == [] then
      if !(builtins.pathExists lockPath) then
        throw "SUNix: Tack override target has no .tack/pins.lock.json"
      else if !(builtins.hasAttr name (builtins.fromJSON (builtins.readFile lockPath))) then
        throw "SUNix: Tack pin '${name}' does not exist"
      else
        recompose original original.inputs { tackOverrides = { ${name} = replacement; }; }
    else if !(builtins.hasAttr name original.inputs) then
      throw "SUNix: flake input '${name}' does not exist in the Tack override path"
    else
      recompose original (original.inputs // {
        ${name} = override original.inputs.${name} rest;
      }) {};

  updated = override flake inputPath;
in
builtins.foldl' (value: name: builtins.getAttr name value) updated attributePath
