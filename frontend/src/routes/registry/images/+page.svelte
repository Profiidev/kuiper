<script lang="ts">
  import { invalidate } from '$app/navigation';
  import Trash from '@lucide/svelte/icons/trash';
  import FormDialog from '@profidev/pleiades/components/form/form-dialog.svelte';
  import * as Card from '@profidev/pleiades/components/ui/card';
  import * as Table from '@profidev/pleiades/components/ui/table';
  import { Badge } from '@profidev/pleiades/components/ui/badge';
  import { Button } from '@profidev/pleiades/components/ui/button';
  import { Input } from '@profidev/pleiades/components/ui/input';
  import { Skeleton } from '@profidev/pleiades/components/ui/skeleton';
  import { CopyButton } from '@profidev/pleiades/components/ui-extra/copy-button';
  import { toast } from '@profidev/pleiades/components/util/general';
  import z from 'zod';
  import {
    type ImageInfo,
    type RepositoryInfo,
    deleteRegistryImage
  } from '#lib/client/index.ts';
  import { byApp, formatSize, pushCommands, shortDigest } from '../format';

  const { data } = $props();

  let repositories: RepositoryInfo[] | undefined = $state();
  let host = $state('');
  let selected: { repository: string; image: ImageInfo } | undefined = $state();
  let deleteOpen = $state(false);

  $effect(() => {
    data.images.then((d) => (repositories = d));
  });
  $effect(() => {
    data.registry.then((h) => (host = h));
  });

  let commands = $derived(pushCommands(host, '<app>'));
  let apps = $derived(byApp(repositories ?? []));

  const startDelete = (repository: string, image: ImageInfo) => {
    selected = { image, repository };
    deleteOpen = true;
  };

  const remove = async () => {
    if (!selected) return;
    const res = await deleteRegistryImage({
      query: { digest: selected.image.digest, repository: selected.repository }
    });
    if (res.error) {
      return {
        error:
          res.response?.status === 409
            ? 'The app runs this image'
            : 'Failed to delete the image'
      };
    }
    toast.success('Image deleted');
    await invalidate((url) => url.pathname.startsWith('/api/registry/images'));
  };
</script>

<div class="grid gap-4">
  <Card.Root>
    <Card.Header>
      <Card.Title>Push an image</Card.Title>
      <Card.Description>
        Log in with an access token as the password, then push to
        <span class="font-mono">{host}/&lt;app&gt;</span> or
        <span class="font-mono">{host}/&lt;app&gt;/&lt;name&gt;</span>. Images
        no app needs anymore are removed after a few days.
      </Card.Description>
    </Card.Header>
    <Card.Content class="grid gap-2">
      {#each commands as command (command)}
        <div class="flex min-w-0 gap-2">
          <Input
            readonly
            value={command}
            class="font-mono"
            aria-label="Command"
          />
          <CopyButton text={command} />
        </div>
      {/each}
    </Card.Content>
  </Card.Root>

  {#if !repositories}
    <Skeleton class="h-48 w-full" />
  {:else if repositories.length === 0}
    <p class="text-muted-foreground">No images pushed yet.</p>
  {:else}
    {#each apps as group (group.app)}
      <Card.Root>
        <Card.Header>
          <Card.Title>
            <a class="hover:underline" href={`/apps/${group.app}`}>
              {group.app}
            </a>
          </Card.Title>
        </Card.Header>
        <Card.Content class="grid gap-6">
          {#each group.repositories as repository (repository.name)}
            <section class="grid gap-2">
              <h4 class="font-mono text-sm font-medium break-all">
                {host}/{repository.name}
              </h4>
              <Table.Root>
                <Table.Header>
                  <Table.Row>
                    <Table.Head>Tags</Table.Head>
                    <Table.Head>Digest</Table.Head>
                    <Table.Head>Size</Table.Head>
                    <Table.Head>Pushed</Table.Head>
                    <Table.Head>Status</Table.Head>
                    <Table.Head></Table.Head>
                  </Table.Row>
                </Table.Header>
                <Table.Body>
                  {#each repository.images as image (image.digest)}
                    <Table.Row>
                      <Table.Cell>
                        <div class="flex flex-wrap gap-1">
                          {#each image.tags as tag (tag)}
                            <Badge variant="secondary" class="font-mono">
                              {tag}
                            </Badge>
                          {:else}
                            <span class="text-muted-foreground">-</span>
                          {/each}
                        </div>
                      </Table.Cell>
                      <Table.Cell class="font-mono" title={image.digest}>
                        {shortDigest(image.digest)}
                      </Table.Cell>
                      <Table.Cell>{formatSize(image.size)}</Table.Cell>
                      <Table.Cell>
                        {image.first_seen?.toLocaleString() ?? '-'}
                      </Table.Cell>
                      <Table.Cell>
                        {#if image.in_use}
                          <Badge>In use</Badge>
                        {:else if image.kept}
                          <Badge variant="outline">Kept</Badge>
                        {:else}
                          <Badge variant="destructive">Removed soon</Badge>
                        {/if}
                      </Table.Cell>
                      <Table.Cell class="text-right">
                        <Button
                          size="icon"
                          variant="destructive"
                          class="cursor-pointer"
                          aria-label={`Delete ${shortDigest(image.digest)}`}
                          disabled={image.in_use}
                          onclick={() => startDelete(repository.name, image)}
                        >
                          <Trash />
                        </Button>
                      </Table.Cell>
                    </Table.Row>
                  {:else}
                    <Table.Row>
                      <Table.Cell colspan={6} class="text-muted-foreground">
                        No images
                      </Table.Cell>
                    </Table.Row>
                  {/each}
                </Table.Body>
              </Table.Root>
            </section>
          {/each}
        </Card.Content>
      </Card.Root>
    {/each}
  {/if}
</div>
<FormDialog
  title="Delete Image"
  description={`This deletes ${selected?.repository}@${shortDigest(selected?.image.digest ?? '')} with all of its tags.`}
  confirm="Delete"
  confirmVariant="destructive"
  onsubmit={remove}
  schema={z.object({})}
  bind:open={deleteOpen}
/>
