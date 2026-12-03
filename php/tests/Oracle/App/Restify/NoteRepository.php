<?php

namespace Binaryk\LaravelRestify\Tests\Oracle\App\Restify;

use Binaryk\LaravelRestify\Http\Requests\RestifyRequest;
use Binaryk\LaravelRestify\Repositories\Repository;
use Binaryk\LaravelRestify\Tests\Oracle\App\Models\Note;

class NoteRepository extends Repository
{
    public static string $model = Note::class;

    // Kept out of the global search, which the `global-search` scenario records for the blog's own repositories.
    public static bool $globallySearchable = false;

    public function fields(RestifyRequest $request): array
    {
        return [
            field('notable_type')->readonly(),

            field('notable_id')->readonly(),

            field('body')->rules('required', 'string', 'min:2'),
        ];
    }
}
