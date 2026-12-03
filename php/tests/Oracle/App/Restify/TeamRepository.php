<?php

namespace Binaryk\LaravelRestify\Tests\Oracle\App\Restify;

use Binaryk\LaravelRestify\Fields\BelongsToMany;
use Binaryk\LaravelRestify\Fields\MorphMany;
use Binaryk\LaravelRestify\Fields\MorphToMany;
use Binaryk\LaravelRestify\Http\Requests\RestifyRequest;
use Binaryk\LaravelRestify\Repositories\Repository;
use Binaryk\LaravelRestify\Tests\Oracle\App\Models\Team;

class TeamRepository extends Repository
{
    public static string $model = Team::class;

    // Kept out of the global search, which the `global-search` scenario records for the blog's own repositories.
    public static bool $globallySearchable = false;

    /**
     * A many-to-many field limits a shown team's members with the team's own default, not the users' one.
     */
    public static int $defaultRelatablePerPage = 2;

    public static function related(): array
    {
        return [
            'users' => BelongsToMany::make('users', UserRepository::class)
                ->withPivot(field('role')->rules('required', 'in:owner,member')),
            'tags' => MorphToMany::make('tags', TagRepository::class),
            'notes' => MorphMany::make('notes', NoteRepository::class),
        ];
    }

    public function fields(RestifyRequest $request): array
    {
        return [
            field('name')->rules('required', 'string', 'max:50'),
        ];
    }
}
