<?php

namespace Binaryk\LaravelRestify\Tests\Oracle\App\Restify\Filters;

use Binaryk\LaravelRestify\Filters\BooleanFilter;
use Binaryk\LaravelRestify\Http\Requests\RestifyRequest;
use Illuminate\Http\Request;

/**
 * A boolean filter with the default key (`featureds`), title and options, and rules on its value.
 */
class FeaturedFilter extends BooleanFilter
{
    public function filter(RestifyRequest $request, $query, $value)
    {
        $query->where('featured', (bool) data_get($value, 'featured'));
    }

    public function options(Request $request): array
    {
        return [
            'Featured' => 'featured',
        ];
    }

    public function rules(Request $request): array
    {
        return [
            'featured' => ['required', 'boolean'],
        ];
    }
}
