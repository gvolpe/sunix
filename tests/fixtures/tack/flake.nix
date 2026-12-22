{
  outputs = args: {
    version = args.tackOverrides.nixpkgs.version or "old";
    fromSelf = args.self.version;
    source = args.self.outPath;
    untouched = "preserved";
  };
}
