import { afterEach, describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen } from '@testing-library/svelte';

const newCliCode = vi.fn();
vi.mock('#lib/client/index.ts', () => ({ newCliCode }));

const sendCliCode = vi.fn();
vi.mock('#lib/backend/cli.ts', () => ({ sendCliCode }));

const Page = (await import('#routes/auth/cli/+page.svelte')).default;

const CODE = '6f1c2a5e-0000-4000-8000-000000000000';

afterEach(() => {
  newCliCode.mockReset();
  sendCliCode.mockReset();
});

describe('cli login page', () => {
  it('hands the code to the cli and closes the window', async () => {
    const close = vi.spyOn(window, 'close').mockImplementation(() => {});
    newCliCode.mockResolvedValue({ data: { code: CODE } });
    sendCliCode.mockResolvedValue(true);
    render(Page);
    expect(
      await screen.findByText(/The CLI is logged in/u)
    ).toBeInTheDocument();
    expect(sendCliCode).toHaveBeenCalledWith(CODE);
    expect(close).toHaveBeenCalledOnce();
    expect(screen.queryByDisplayValue(CODE)).not.toBeInTheDocument();
  });

  it('shows the code when the cli does not answer', async () => {
    const close = vi.spyOn(window, 'close').mockImplementation(() => {});
    newCliCode.mockResolvedValue({ data: { code: CODE } });
    sendCliCode.mockResolvedValue(false);
    render(Page);
    expect(
      await screen.findByText(/Paste this code into it/u)
    ).toBeInTheDocument();
    expect(screen.getByDisplayValue(CODE)).toBeInTheDocument();
    expect(close).not.toHaveBeenCalled();
  });

  it('retries after a failed code request', async () => {
    vi.spyOn(window, 'close').mockImplementation(() => {});
    newCliCode.mockResolvedValueOnce({ error: 'nope' });
    render(Page);
    const retry = await screen.findByRole('button', { name: /Try again/u });
    expect(screen.getByText(/Failed to get a login code/u)).toBeInTheDocument();
    expect(sendCliCode).not.toHaveBeenCalled();

    newCliCode.mockResolvedValueOnce({ data: { code: CODE } });
    sendCliCode.mockResolvedValue(true);
    await fireEvent.click(retry);
    expect(
      await screen.findByText(/The CLI is logged in/u)
    ).toBeInTheDocument();
  });
});
