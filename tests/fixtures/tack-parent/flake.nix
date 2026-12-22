{
  outputs = { self, nix-config }: {
    version = nix-config.fromSelf;
    fromSelf = self.version;
    source = nix-config.source;
    untouched = nix-config.untouched;
  };
}
