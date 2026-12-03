<?php

namespace Binaryk\LaravelRestify\Tests\Oracle\App\Restify;

use Binaryk\LaravelRestify\Contracts\RestifySearchable;
use Binaryk\LaravelRestify\Fields\BelongsTo;
use Binaryk\LaravelRestify\Fields\HasMany;
use Binaryk\LaravelRestify\Http\Requests\RestifyRequest;
use Binaryk\LaravelRestify\MCP\Concerns\HasMcpTools;
use Binaryk\LaravelRestify\Repositories\Repository;
use Binaryk\LaravelRestify\Tests\Oracle\App\Models\Post;
use Binaryk\LaravelRestify\Tests\Oracle\App\Restify\Actions\ArchivePostsAction;
use Binaryk\LaravelRestify\Tests\Oracle\App\Restify\Actions\ExportPostsAction;
use Binaryk\LaravelRestify\Tests\Oracle\App\Restify\Actions\PublishPostAction;
use Binaryk\LaravelRestify\Tests\Oracle\App\Restify\Actions\PublishPostsAction;
use Binaryk\LaravelRestify\Tests\Oracle\App\Restify\Getters\PostStatsGetter;
use Binaryk\LaravelRestify\Tests\Oracle\App\Restify\Getters\PostWordCountGetter;
use Illuminate\Support\Str;

class PostRepository extends Repository
{
    /**
     * Agents may do everything with posts: every MCP operation is turned on below.
     */
    use HasMcpTools;

    public static string $model = Post::class;

    /**
     * The global search shows each post's title, under the subtitle below, and at most three posts.
     */
    public static string $title = 'title';

    public static int $globalSearchResults = 3;

    public static array $search = [
        'id',
        'title',
        'body',
    ];

    public static array $match = [
        'id' => RestifySearchable::MATCH_INTEGER,
        'title' => RestifySearchable::MATCH_TEXT,
        'user_id' => RestifySearchable::MATCH_ARRAY,
        'votes' => RestifySearchable::MATCH_INTEGER,
        'featured' => RestifySearchable::MATCH_BOOL,
        'rating' => RestifySearchable::MATCH_BETWEEN,
        'published_at' => RestifySearchable::MATCH_DATETIME,
        'body' => RestifySearchable::MATCH_TEXT,
    ];

    public static array $sort = [
        'id',
        'title',
        'votes',
        'published_at',
        'created_at',
    ];

    public static function related(): array
    {
        return [
            'user' => BelongsTo::make('user', UserRepository::class),
            'comments' => HasMany::make('comments', CommentRepository::class),
            'tags',
        ];
    }

    public function subtitle(): ?string
    {
        return $this->resource->votes.' votes';
    }

    public function fields(RestifyRequest $request): array
    {
        return [
            // The author is set by the model when the post is created (Post::booted), so clients cannot write it.
            field('user_id')->readonly(),

            field('title')
                ->rules('required', 'string', 'max:255')
                ->messages(['required' => 'A post needs a title.']),

            field('body')->rules('nullable', 'string')->hideFromIndex(),

            field('excerpt', fn () => Str::limit((string) $this->body, 20))->readonly(),

            field('votes')->rules('integer', 'min:0'),

            field('featured')
                ->rules('boolean')
                ->canSee(fn (RestifyRequest $request) => (bool) $request->user()?->isAdmin())
                ->canStore(fn (RestifyRequest $request) => (bool) $request->user()?->isAdmin())
                ->canUpdate(fn (RestifyRequest $request) => (bool) $request->user()?->isAdmin()),

            field('rating')->rules('nullable', 'numeric', 'between:0,10'),

            field('published_at')->rules('nullable', 'date'),

            field('created_at')->readonly(),
        ];
    }

    public function actions(RestifyRequest $request): array
    {
        return [
            PublishPostsAction::new()
                ->onlyOnIndex()
                ->canRun(fn (RestifyRequest $request, Post $post) => $request->user()->can('update', $post)),

            PublishPostAction::new()->onlyOnShow(),

            ExportPostsAction::new()->standalone(),

            ArchivePostsAction::new()
                ->onlyOnIndex()
                ->canSee(fn (RestifyRequest $request) => (bool) $request->user()?->isAdmin()),
        ];
    }

    public function getters(RestifyRequest $request): array
    {
        return [
            PostStatsGetter::new()->onlyOnIndex(),

            PostWordCountGetter::new()->onlyOnShow(),
        ];
    }

    public function mcpAllowsShow(): bool
    {
        return true;
    }

    public function mcpAllowsStore(): bool
    {
        return true;
    }

    public function mcpAllowsUpdate(): bool
    {
        return true;
    }

    public function mcpAllowsDelete(): bool
    {
        return true;
    }

    public function mcpAllowsActions(): bool
    {
        return true;
    }

    public function mcpAllowsGetters(): bool
    {
        return true;
    }
}
