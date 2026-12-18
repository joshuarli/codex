##! Feed staged release archives to Buildlib's locked installer without a network fetch.
use tool_cache
use tool_install

proc fetch_staged(url: Str, size: Int, dest: Path) -> Result[Unit, Error] {
  let parts = url.split("/")
  let filename = parts[parts.len() - 1]
  let source = fp"{args[0]}/{filename}"
  let stat = fs.stat(source, follow_symlinks: false)?
  if stat.kind != "file" or stat.size != size {
    return Err(tool_cache.CacheError.Invalid(f"{filename}: expected a regular file with {size} bytes"))
  }
  let _ = fs.copy_file(source, dest, reflink: "never")?
  Ok()
}

match tool_install.install_command(args[1..], fetch_staged) {
  Ok(_) => { exit 0 }
  Err(failure) => {
    eprint $failure.message
    exit 1
  }
}
