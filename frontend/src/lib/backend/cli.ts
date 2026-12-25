// Port the `kuiper` CLI waits on for the login code, see `CODE_SERVER_PORT` in `cli/src/auth.rs`
export const CLI_CODE_PORT = 47_391;

/** Hands the login code to the CLI on this machine, true if the CLI took it. */
export const sendCliCode = async (code: string) => {
  try {
    const res = await fetch(
      `http://localhost:${CLI_CODE_PORT}/?code=${encodeURIComponent(code)}`
    );
    return res.ok;
  } catch {
    return false;
  }
};
