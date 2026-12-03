<?php

namespace Binaryk\LaravelRestify\Tests\Oracle\App\Restify\Filters;

use Binaryk\LaravelRestify\Filters\MultiSelectFilter;
use Binaryk\LaravelRestify\Http\Requests\RestifyRequest;
use Illuminate\Http\Request;

/**
 * A multiselect filter: posts by any of the chosen authors. The repository shows it to admins only.
 */
class AuthorsFilter extends MultiSelectFilter
{
    public function filter(RestifyRequest $request, $query, $value)
    {
        $query->whereIn('user_id', (array) $value);
    }

    public function options(Request $request): array
    {
        return [
            'Ada Admin' => 1,
            'Bob Writer' => 2,
        ];
    }

    public function rules(Request $request): array
    {
        return [];
    }
}
