<?php

namespace Binaryk\LaravelRestify\Tests\Oracle\App\Restify;

use Binaryk\LaravelRestify\Contracts\RestifySearchable;
use Binaryk\LaravelRestify\Fields\BelongsTo;
use Binaryk\LaravelRestify\Http\Requests\RestifyRequest;
use Binaryk\LaravelRestify\MCP\Concerns\HasMcpTools;
use Binaryk\LaravelRestify\Repositories\Repository;
use Binaryk\LaravelRestify\Tests\Oracle\App\Models\Comment;

class CommentRepository extends Repository
{
    /**
     * Agents may list comments and show one, with a shorter list, as the token-saving pattern of the MCP fields
     * guide does.
     */
    use HasMcpTools;

    public static string $model = Comment::class;

    public static array $search = [
        'body',
    ];

    public static array $match = [
        'post_id' => RestifySearchable::MATCH_INTEGER,
    ];

    public static function related(): array
    {
        return [
            'user' => BelongsTo::make('user', UserRepository::class),
            'post',
        ];
    }

    public function fields(RestifyRequest $request): array
    {
        return [
            field('post_id')->rules('required', 'integer', 'exists:posts,id'),

            // The fields guide's pattern for an author column: never shown, always the logged-in user.
            field('user_id')->hidden()->value(fn (RestifyRequest $request) => $request->user()->id),

            field('body')->rules('required', 'string', 'min:2'),

            field('created_at')->readonly(),
        ];
    }

    public function mcpAllowsShow(): bool
    {
        return true;
    }

    public function fieldsForMcpIndex(RestifyRequest $request): array
    {
        return [
            field('body'),
        ];
    }
}
