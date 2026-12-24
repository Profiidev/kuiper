import type { Webhook } from '#lib/client/index.ts';

/** The Kuiper URL the action takes: the webhook URL without `api/webhook/<app>`. */
export const siteUrl = (webhook: Webhook, app: string): string =>
  webhook.url.slice(0, -`api/webhook/${app}`.length).replace(/\/$/, '');

/** Workflow steps that push the image to Kuiper and redeploy the app. */
export const workflow = (webhook: Webhook, app: string): string => {
  const kuiper = [
    '- uses: profiidev/kuiper@v0',
    '  id: kuiper',
    '  with:',
    `    url: ${siteUrl(webhook, app)}`,
    ...(webhook.registry ? [`    registry: ${webhook.registry}`] : []),
    `    token: \${{ secrets.KUIPER_TOKEN }}`,
    `    app: ${app}`
  ];
  if (!webhook.registry) {
    return kuiper.join('\n');
  }
  return [
    ...kuiper,
    '- uses: docker/setup-buildx-action@v4',
    '- uses: docker/build-push-action@v7',
    '  with:',
    '    push: true',
    `    tags: \${{ steps.kuiper.outputs.image }}`
  ].join('\n');
};

export const curl = (webhook: Webhook): string =>
  `curl -X POST -H "Authorization: Bearer $KUIPER_TOKEN" ${webhook.url}`;
