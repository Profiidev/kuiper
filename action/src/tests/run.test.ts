import { beforeEach, describe, expect, it, vi } from 'vitest';

vi.mock('@actions/core');
vi.mock('node:child_process');

const core = await import('@actions/core'),
  { execFileSync } = await import('node:child_process'),
  { post, run } = await import('../run'),
  fetchMock = vi.fn<typeof fetch>(),
  state = new Map<string, string>(),
  setInputs = (inputs: Record<string, string>) => {
    vi.mocked(core.getInput).mockImplementation((name) => inputs[name] ?? '');
  },
  all = {
    app: 'web',
    registry: 'registry.example.com',
    token: 'kpr_secret',
    url: 'https://kuiper.example.com'
  },
  sent = () => {
    const [[url, init]] = fetchMock.mock.calls;
    return { body: JSON.parse(init?.body as string), init, url };
  },
  // Runs main, then post with the state main saved, like the runner
  job = async () => {
    await run();
    await post();
  };

beforeEach(() => {
  vi.resetAllMocks();
  state.clear();
  vi.mocked(core.saveState).mockImplementation((key, value) => {
    state.set(key, String(value));
  });
  vi.mocked(core.getState).mockImplementation((key) => state.get(key) ?? '');
  fetchMock.mockResolvedValue(new Response(null, { status: 202 }));
  vi.stubGlobal('fetch', fetchMock);
  setInputs({});
});

describe('login', () => {
  it('logs in with the token on stdin', async () => {
    setInputs({ registry: all.registry, token: all.token });
    await run();
    expect(execFileSync).toHaveBeenCalledExactlyOnceWith(
      'docker',
      ['login', 'registry.example.com', '-u', 'token', '--password-stdin'],
      { input: 'kpr_secret', stdio: ['pipe', 'inherit', 'inherit'] }
    );
    expect(vi.mocked(execFileSync).mock.calls[0][2]).not.toHaveProperty(
      'shell'
    );
    expect(core.setFailed).not.toHaveBeenCalled();
  });

  it('warns and skips without a token', async () => {
    setInputs({ registry: all.registry });
    await run();
    expect(execFileSync).not.toHaveBeenCalled();
    expect(core.warning).toHaveBeenCalledWith(
      'Registry given without token, skipping the login'
    );
  });

  it('skips without a registry', async () => {
    setInputs({ token: all.token });
    await run();
    expect(execFileSync).not.toHaveBeenCalled();
  });

  it('fails without leaking the token', async () => {
    setInputs({ registry: all.registry, token: all.token });
    vi.mocked(execFileSync).mockImplementation(() => {
      throw Object.assign(new Error('Command failed: kpr_secret'), {
        status: 1
      });
    });
    await run();
    expect(core.setFailed).toHaveBeenCalledWith(
      'docker login failed (exit code 1)'
    );
    expect(state.has('deploy')).toBe(false);
  });

  it('reports an unknown exit code when docker is missing', async () => {
    setInputs({ registry: all.registry, token: all.token });
    vi.mocked(execFileSync).mockImplementation(() => {
      throw new Error('spawn docker ENOENT');
    });
    await run();
    expect(core.setFailed).toHaveBeenCalledWith(
      'docker login failed (exit code unknown)'
    );
  });

  it('masks the token before anything runs', async () => {
    setInputs(all);
    await run();
    const [mask] = vi.mocked(core.setSecret).mock.invocationCallOrder;
    expect(core.setSecret).toHaveBeenCalledWith('kpr_secret');
    expect(mask).toBeLessThan(
      vi.mocked(execFileSync).mock.invocationCallOrder[0]
    );
  });
});

describe('image', () => {
  it('names the image of the app', async () => {
    setInputs({ app: 'web', registry: all.registry });
    await run();
    expect(core.setOutput).toHaveBeenCalledWith(
      'image',
      'registry.example.com/web:latest'
    );
  });

  it('uses the tag', async () => {
    setInputs({ app: 'web', registry: all.registry, tag: 'v2' });
    await run();
    expect(core.setOutput).toHaveBeenCalledWith(
      'image',
      'registry.example.com/web:v2'
    );
  });

  it('needs registry and app', async () => {
    setInputs({ app: 'web' });
    await run();
    setInputs({ registry: all.registry });
    await run();
    expect(core.setOutput).not.toHaveBeenCalled();
  });
});

describe('deploy', () => {
  it('redeploys after the job when it pushes', async () => {
    setInputs(all);
    await run();
    expect(fetchMock).not.toHaveBeenCalled();
    await post();
    const { body, init, url } = sent();
    expect(url).toBe('https://kuiper.example.com/api/webhook/web');
    expect(init?.method).toBe('POST');
    expect(init?.headers).toEqual({
      Authorization: 'Bearer kpr_secret',
      'Content-Type': 'application/json'
    });
    expect(body).toEqual({ tag: 'latest' });
  });

  it('sends the pushed tag', async () => {
    setInputs({ ...all, tag: 'v2' });
    await job();
    expect(sent().body).toEqual({ tag: 'v2' });
  });

  it('redeploys right away without a registry', async () => {
    setInputs({ app: 'web', token: all.token, url: all.url });
    await run();
    expect(fetchMock).toHaveBeenCalledOnce();
    expect(sent().body).toEqual({});
    await post();
    expect(fetchMock).toHaveBeenCalledOnce();
  });

  it('sends only a given tag without a registry', async () => {
    setInputs({ app: 'web', tag: 'v3', token: all.token, url: all.url });
    await run();
    expect(sent().body).toEqual({ tag: 'v3' });
  });

  it('follows an explicit mode', async () => {
    setInputs({ ...all, deploy: 'main' });
    await run();
    expect(fetchMock).toHaveBeenCalledOnce();
    await post();
    expect(fetchMock).toHaveBeenCalledOnce();

    fetchMock.mockClear();
    setInputs({ app: 'web', deploy: 'post', token: all.token, url: all.url });
    await run();
    expect(fetchMock).not.toHaveBeenCalled();
    await post();
    expect(fetchMock).toHaveBeenCalledOnce();
  });

  it('never redeploys with false', async () => {
    setInputs({ ...all, deploy: 'false' });
    await job();
    expect(fetchMock).not.toHaveBeenCalled();
    expect(execFileSync).toHaveBeenCalledOnce();
  });

  it('refuses an unknown mode', async () => {
    setInputs({ ...all, deploy: 'later' });
    await run();
    expect(core.setFailed).toHaveBeenCalledWith(
      'Invalid deploy: later, use one of auto, main, post, false'
    );
    expect(execFileSync).not.toHaveBeenCalled();
  });

  it('warns about missing inputs next to a url', async () => {
    setInputs({ app: 'web', url: all.url });
    await job();
    expect(fetchMock).not.toHaveBeenCalled();
    expect(core.warning).toHaveBeenCalledWith(
      'Redeploy needs url, token and app, skipping it'
    );
  });

  it('skips quietly without a url', async () => {
    setInputs({ app: 'web', registry: all.registry, token: all.token });
    await job();
    expect(fetchMock).not.toHaveBeenCalled();
    expect(core.warning).not.toHaveBeenCalled();
  });

  it('trims slashes of the url and encodes the app', async () => {
    setInputs({ app: 'a b', token: all.token, url: 'https://k.example/x//' });
    await run();
    expect(sent().url).toBe('https://k.example/x/api/webhook/a%20b');
  });

  it('fails with the answer of Kuiper, not the token', async () => {
    fetchMock.mockResolvedValue(new Response('app not found', { status: 404 }));
    setInputs({ app: 'web', token: all.token, url: all.url });
    await run();
    expect(core.setFailed).toHaveBeenCalledWith(
      'Redeploy of web failed with 404: app not found'
    );
    expect(vi.mocked(core.setFailed).mock.calls[0][0]).not.toContain(
      'kpr_secret'
    );
  });

  it('fails in post when the redeploy fails', async () => {
    fetchMock.mockRejectedValue(new Error('connection refused'));
    setInputs(all);
    await job();
    expect(core.setFailed).toHaveBeenCalledWith('connection refused');
  });

  it('marks the next run as post', async () => {
    await run();
    expect(state.get('isPost')).toBe('true');
  });
});

describe('entry point', () => {
  it('runs main first and post with the saved state', async () => {
    setInputs({ ...all, deploy: 'later' });
    await import('../index');
    await vi.waitFor(() => {
      expect(core.setFailed).toHaveBeenCalledWith(
        'Invalid deploy: later, use one of auto, main, post, false'
      );
    });
    expect(state.get('isPost')).toBe('true');
  });
});
