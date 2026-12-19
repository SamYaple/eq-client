- Development builds compile the client's own crates unoptimised with line
  tables only (dependencies stay optimised). A one-line renderer edit rebuilds
  in about 20 s instead of about 180 s, and a cold workspace test build takes
  less than half as long. Release builds are unchanged; play with `--release`.
