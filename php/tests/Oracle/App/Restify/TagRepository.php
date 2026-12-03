<?php

namespace Binaryk\LaravelRestify\Tests\Oracle\App\Restify;

use Binaryk\LaravelRestify\Http\Requests\RestifyRequest;
use Binaryk\LaravelRestify\Repositories\Repository;
use Binaryk\LaravelRestify\Tests\Oracle\App\Models\Tag;

class TagRepository extends Repository
{
    public static string $model = Tag::class;

    public static array $search = [
        'name',
    ];

    public static function related(): array
    {
        return [
            'posts',
        ];
    }

    public function fields(RestifyRequest $request): array
    {
        return [
            field('name')->rules('required', 'string', 'max:50', 'unique:tags,name'),
        ];
    }
}
