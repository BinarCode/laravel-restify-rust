<?php

namespace Binaryk\LaravelRestify\Tests\Oracle\App\Restify\Filters;

use Binaryk\LaravelRestify\Filters\SelectFilter;
use Binaryk\LaravelRestify\Http\Requests\RestifyRequest;
use Illuminate\Http\Request;

/**
 * A select filter with a custom key, title and description: published or draft posts.
 */
class StatusFilter extends SelectFilter
{
    public static $uriKey = 'status';

    public ?string $title = 'Status';

    public string $description = 'Published or draft posts.';

    public function filter(RestifyRequest $request, $query, $value)
    {
        match ($value) {
            'published' => $query->whereNotNull('published_at'),
            'draft' => $query->whereNull('published_at'),
            default => null,
        };
    }

    public function options(Request $request): array
    {
        return [
            'Published' => 'published',
            'Draft' => 'draft',
        ];
    }

    public function rules(Request $request): array
    {
        return [];
    }
}
