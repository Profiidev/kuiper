<script lang="ts">
  import { invalidate } from '$app/navigation';
  import Trash from '@lucide/svelte/icons/trash';
  import FormDialog from '@profidev/pleiades/components/form/form-dialog.svelte';
  import ChevronRight from '@lucide/svelte/icons/chevron-right';
  import * as Card from '@profidev/pleiades/components/ui/card';
  import * as Collapsible from '@profidev/pleiades/components/ui/collapsible';
  import { ScrollArea } from '@profidev/pleiades/components/ui/scroll-area';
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

  const imageCount = (list: RepositoryInfo[]) =>
    list.reduce((sum, r) => sum + r.images.length, 0);
  const count = (n: number, one: string, many: string) =>
    `${n} ${n === 1 ? one : many}`;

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

<div class="flex h-full min-h-0 flex-col p-4">
  <div class="ml-7 md:m-0">
    <h3 class="text-xl font-medium">Images</h3>
    <p class="text-muted-foreground text-sm">
      Images of the apps you can access. Images no app needs anymore are removed
      after a few days.
    </p>
  </div>
  <ScrollArea class="mt-4 min-h-0 grow">
    <div class="grid gap-4">
      <Card.Root>
        <Card.Header>
          <Card.Title>Push an image</Card.Title>
          <Card.Description>
            Log in with an access token as the password, then push to
            <span class="font-mono">{host}/&lt;app&gt;</span> or
            <span class="font-mono">{host}/&lt;app&gt;/&lt;name&gt;</span>.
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
            <Collapsible.Root open>
              <Card.Header>
                <div class="flex items-center gap-2">
                  <Collapsible.Trigger
                    class="group cursor-pointer"
                    aria-label={`Toggle app ${group.app}`}
                  >
                    <ChevronRight
                      class="text-muted-foreground size-4 transition-transform group-data-[state=open]:rotate-90"
                    />
                  </Collapsible.Trigger>
                  <Card.Title>
                    <a class="hover:underline" href={`/apps/${group.app}`}>
                      {group.app}
                    </a>
                  </Card.Title>
                  <span class="text-muted-foreground ml-auto text-sm">
                    {count(
                      group.repositories.length,
                      'repository',
                      'repositories'
                    )} · {count(
                      imageCount(group.repositories),
                      'image',
                      'images'
                    )}
                  </span>
                </div>
              </Card.Header>
              <Collapsible.Content>
                <Card.Content class="mt-4 grid gap-2">
                  {#each group.repositories as repository (repository.name)}
                    <Collapsible.Root class="rounded-lg border">
                      <Collapsible.Trigger
                        class="group hover:bg-muted/50 flex w-full cursor-pointer items-center gap-2 rounded-lg p-3 text-left"
                      >
                        <ChevronRight
                          class="text-muted-foreground size-4 shrink-0 transition-transform group-data-[state=open]:rotate-90"
                        />
                        <span class="min-w-0 font-mono text-sm break-all">
                          {repository.name}
                        </span>
                        {#if repository.images.some((i) => i.in_use)}
                          <Badge>In use</Badge>
                        {/if}
                        <span
                          class="text-muted-foreground ml-auto shrink-0 text-sm"
                        >
                          {count(repository.images.length, 'image', 'images')} · {formatSize(
                            repository.images.reduce(
                              (sum, i) => sum + i.size,
                              0
                            )
                          )}
                        </span>
                      </Collapsible.Trigger>
                      <Collapsible.Content class="border-t px-3 pb-2">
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
                                      <Badge
                                        variant="secondary"
                                        class="font-mono"
                                      >
                                        {tag}
                                      </Badge>
                                    {:else}
                                      <span class="text-muted-foreground">
                                        -
                                      </span>
                                    {/each}
                                  </div>
                                </Table.Cell>
                                <Table.Cell
                                  class="font-mono"
                                  title={image.digest}
                                >
                                  {shortDigest(image.digest)}
                                </Table.Cell>
                                <Table.Cell>
                                  {formatSize(image.size)}
                                </Table.Cell>
                                <Table.Cell>
                                  {image.first_seen?.toLocaleString() ?? '-'}
                                </Table.Cell>
                                <Table.Cell>
                                  {#if image.in_use}
                                    <Badge>In use</Badge>
                                  {:else if image.kept}
                                    <Badge variant="outline">Kept</Badge>
                                  {:else}
                                    <Badge variant="destructive">
                                      Removed soon
                                    </Badge>
                                  {/if}
                                </Table.Cell>
                                <Table.Cell class="text-right">
                                  <Button
                                    size="icon"
                                    variant="destructive"
                                    class="cursor-pointer"
                                    aria-label={`Delete ${shortDigest(image.digest)}`}
                                    disabled={image.in_use}
                                    onclick={() =>
                                      startDelete(repository.name, image)}
                                  >
                                    <Trash />
                                  </Button>
                                </Table.Cell>
                              </Table.Row>
                            {:else}
                              <Table.Row>
                                <Table.Cell
                                  colspan={6}
                                  class="text-muted-foreground"
                                >
                                  No images
                                </Table.Cell>
                              </Table.Row>
                            {/each}
                          </Table.Body>
                        </Table.Root>
                      </Collapsible.Content>
                    </Collapsible.Root>
                  {/each}
                </Card.Content>
              </Collapsible.Content>
            </Collapsible.Root>
          </Card.Root>
        {/each}
      {/if}
    </div>
  </ScrollArea>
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
