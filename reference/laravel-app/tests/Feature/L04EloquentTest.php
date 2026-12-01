<?php

namespace Tests\Feature;

use App\Enums\PostStatus;
use App\Models\Comment;
use App\Models\Post;
use App\Models\Tag;
use App\Models\User;
use Illuminate\Foundation\Testing\RefreshDatabase;
use Illuminate\Support\Carbon;
use Illuminate\Support\Facades\DB;
use PHPUnit\Framework\Attributes\Group;
use RuntimeException;
use Tests\TestCase;

/**
 * Runs on SQLite by default (L04). `reference/ref.sh check` runs it again
 * against MySQL (L05).
 */
#[Group('L04')]
#[Group('L05')]
class L04EloquentTest extends TestCase
{
    use RefreshDatabase;

    public function test_create_read_update_delete(): void
    {
        $user = User::factory()->create();
        $post = $user->posts()->create(['title' => '  First  ', 'body' => 'Some body text', 'status' => PostStatus::Draft]);

        $this->assertSame('First', $post->fresh()->title, 'mutator trims');
        $post->update(['body' => 'Changed body']);
        $this->assertSame('Changed body', Post::find($post->id)->body);

        $post->forceDelete();
        $this->assertNull(Post::withTrashed()->find($post->id));
    }

    public function test_relations_and_eager_loading(): void
    {
        $user = User::factory()->create();
        $tags = Tag::factory(2)->create();
        $post = Post::factory()->for($user)->hasAttached($tags)->create();
        $post->comments()->create(['author' => 'Ann', 'body' => 'Nice']);

        $this->assertTrue($post->user->is($user));
        $this->assertCount(2, $post->tags);
        $this->assertSame('Ann', $post->comments->first()->author);
        $this->assertTrue(Comment::first()->post->is($post));
        $this->assertCount(1, $tags[0]->posts);

        DB::enableQueryLog();
        $posts = Post::with(['user', 'tags', 'comments'])->get();
        $posts->each(fn (Post $p) => [$p->user->name, $p->tags->count(), $p->comments->count()]);
        $this->assertCount(4, DB::getQueryLog(), 'one query per relation, not per post');

        $post->tags()->detach($tags[0]);
        $this->assertCount(1, $post->fresh()->tags);
    }

    public function test_scopes_and_casts(): void
    {
        Post::factory(2)->published()->create();
        $draft = Post::factory()->create(['meta' => ['words' => 3, 'nested' => ['a' => true]]]);

        $this->assertSame(2, Post::published()->count());
        $draft = $draft->fresh();
        $this->assertSame(PostStatus::Draft, $draft->status);
        $this->assertSame(['words' => 3, 'nested' => ['a' => true]], $draft->meta);

        $draft->update(['published_at' => '2026-01-02 03:04:05']);
        $this->assertInstanceOf(Carbon::class, $draft->fresh()->published_at);
        $this->assertSame('2026-01-02T03:04:05', $draft->fresh()->published_at->format('Y-m-d\TH:i:s'));
        $this->assertSame('Draft', $draft->status->label());
    }

    public function test_accessors(): void
    {
        $post = Post::factory()->create(['body' => 'This body is long enough to be cut']);
        $this->assertSame('This body is long en...', $post->excerpt);
    }

    public function test_pagination(): void
    {
        Post::factory(7)->published()->create();
        $page = Post::published()->orderBy('id')->paginate(3, page: 3);

        $this->assertSame(7, $page->total());
        $this->assertSame(3, $page->lastPage());
        $this->assertCount(1, $page->items());
        $this->get('/posts?page=2')->assertOk()->assertSee('?page=3', false);
    }

    public function test_soft_deletes(): void
    {
        $post = Post::factory()->create();
        $post->delete();

        $this->assertNull(Post::find($post->id));
        $this->assertNotNull(Post::withTrashed()->find($post->id));
        $this->assertSame(1, Post::onlyTrashed()->count());

        $post->restore();
        $this->assertNotNull(Post::find($post->id));
    }

    public function test_transactions_roll_back(): void
    {
        $user = User::factory()->create();
        try {
            DB::transaction(function () use ($user) {
                Post::factory()->for($user)->create(['title' => 'Rolled back']);
                throw new RuntimeException('abort');
            });
        } catch (RuntimeException) {
        }
        $this->assertDatabaseMissing('posts', ['title' => 'Rolled back']);

        DB::transaction(fn () => Post::factory()->for($user)->create(['title' => 'Committed']));
        $this->assertDatabaseHas('posts', ['title' => 'Committed']);
    }
}
