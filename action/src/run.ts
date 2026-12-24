import * as core from '@actions/core';
import { execFileSync } from 'node:child_process';

type Mode = 'auto' | 'main' | 'post' | 'false';
const MODES: readonly Mode[] = ['auto', 'main', 'post', 'false'];

interface Inputs {
  url: string;
  registry: string;
  token: string;
  app: string;
  tag: string;
  deploy: Mode;
}

const isMode = (value: string): value is Mode =>
    MODES.some((mode) => mode === value),
  read = (): Inputs => {
    const deploy = core.getInput('deploy') || 'auto';
    if (!isMode(deploy)) {
      throw new Error(
        `Invalid deploy: ${deploy}, use one of ${MODES.join(', ')}`
      );
    }
    const inputs = {
      app: core.getInput('app'),
      deploy,
      registry: core.getInput('registry'),
      tag: core.getInput('tag'),
      token: core.getInput('token'),
      url: core.getInput('url')
    };
    if (inputs.token) {
      core.setSecret(inputs.token);
    }
    return inputs;
  },
  // Args go straight to execve, never through a shell, and the token only through stdin.
  docker = (args: string[], input: string) => {
    try {
      execFileSync('docker', args, {
        input,
        stdio: ['pipe', 'inherit', 'inherit']
      });
    } catch (error) {
      const status =
        error instanceof Error && 'status' in error
          ? String(error.status)
          : 'unknown';
      throw new Error(`docker ${args[0]} failed (exit code ${status})`, {
        cause: error
      });
    }
  },
  // The tag pushed by this job, or only one asked for when nothing is pushed.
  deployTag = (inputs: Inputs) =>
    inputs.registry ? inputs.tag || 'latest' : inputs.tag || undefined,
  when = (inputs: Inputs): Mode => {
    if (inputs.deploy !== 'auto') {
      return inputs.deploy;
    }
    return inputs.registry ? 'post' : 'main';
  },
  deploy = async (inputs: Inputs) => {
    const { url, token, app } = inputs;
    if (!url || !token || !app) {
      if (url) {
        core.warning('Redeploy needs url, token and app, skipping it');
      } else {
        core.info('No url given, skipping the redeploy');
      }
      return;
    }
    const tag = deployTag(inputs),
      res = await fetch(
        `${url.replace(/\/+$/, '')}/api/webhook/${encodeURIComponent(app)}`,
        {
          body: JSON.stringify(tag ? { tag } : {}),
          headers: {
            Authorization: `Bearer ${token}`,
            'Content-Type': 'application/json'
          },
          method: 'POST'
        }
      );
    if (res.status !== 202) {
      const text = await res.text().catch(() => '');
      throw new Error(
        `Redeploy of ${app} failed with ${res.status}${text ? `: ${text}` : ''}`
      );
    }
    core.info(`Redeploy of ${app}${tag ? ` with tag ${tag}` : ''} requested`);
  };

export const run = async (): Promise<void> => {
  try {
    core.saveState('isPost', 'true');
    const inputs = read();

    if (inputs.registry && inputs.token) {
      docker(
        ['login', inputs.registry, '-u', 'token', '--password-stdin'],
        inputs.token
      );
      core.info(`Logged in to ${inputs.registry}`);
    } else if (inputs.registry) {
      core.warning('Registry given without token, skipping the login');
    }

    if (inputs.registry && inputs.app) {
      core.setOutput(
        'image',
        `${inputs.registry}/${inputs.app}:${inputs.tag || 'latest'}`
      );
    }

    const mode = when(inputs);
    if (mode === 'main') {
      await deploy(inputs);
    } else if (mode === 'post') {
      core.saveState('deploy', 'true');
    }
  } catch (error) {
    core.setFailed(error instanceof Error ? error.message : String(error));
  }
};

export const post = async (): Promise<void> => {
  try {
    if (core.getState('deploy') === 'true') {
      await deploy(read());
    }
  } catch (error) {
    core.setFailed(error instanceof Error ? error.message : String(error));
  }
};
