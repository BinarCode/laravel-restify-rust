<?php

namespace Binaryk\LaravelRestify\Tests\Oracle\App\Restify;

use Binaryk\LaravelRestify\Contracts\RestifySearchable;
use Binaryk\LaravelRestify\Fields\HasMany;
use Binaryk\LaravelRestify\Http\Requests\RestifyRequest;
use Binaryk\LaravelRestify\MCP\Concerns\HasMcpTools;
use Binaryk\LaravelRestify\Repositories\Repository;
use Binaryk\LaravelRestify\Tests\Oracle\App\Models\User;

class UserRepository extends Repository
{
    /**
     * The trait's defaults: agents may only list users, plus the profile tool that every `users` repository with the
     * trait gets.
     */
    use HasMcpTools;

    public static string $model = User::class;

    public static array $search = [
        'name',
        'email',
    ];

    public static array $match = [
        'email' => RestifySearchable::MATCH_TEXT,
        'is_admin' => RestifySearchable::MATCH_BOOL,
    ];

    public static array $sort = [
        'name',
    ];

    public static function related(): array
    {
        return [
            'posts' => HasMany::make('posts', PostRepository::class),
        ];
    }

    public function fields(RestifyRequest $request): array
    {
        return [
            field('name')->rules('required', 'string', 'max:255'),

            field('email')
                ->rules('required', 'email')
                ->canSee(fn (RestifyRequest $request) => (bool) $request->user()?->isAdmin()),

            field('is_admin')->readonly(),

            field('email_verified_at')->readonly()->hideFromIndex(),

            field('created_at')->readonly(),
        ];
    }
}
