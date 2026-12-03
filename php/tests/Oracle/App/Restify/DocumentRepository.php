<?php

namespace Binaryk\LaravelRestify\Tests\Oracle\App\Restify;

use Binaryk\LaravelRestify\Fields\File;
use Binaryk\LaravelRestify\Fields\Image;
use Binaryk\LaravelRestify\Http\Requests\RestifyRequest;
use Binaryk\LaravelRestify\Repositories\Repository;
use Binaryk\LaravelRestify\Tests\Oracle\App\Models\Document;

/**
 * The file fields: an attachment stored under a random name, with its original name and size, which a new upload
 * replaces and a delete removes; a cover image stored under a fixed name, which a client may remove; and a plain
 * file field that takes a URL.
 */
class DocumentRepository extends Repository
{
    public static string $model = Document::class;

    // Kept out of the global search, which the `global-search` scenario records for the blog's own repositories.
    public static bool $globallySearchable = false;

    public function fields(RestifyRequest $request): array
    {
        return [
            field('title')->rules('required', 'string'),

            File::make('attachment')
                ->path('documents')
                ->storeOriginalName('attachment_name')
                ->storeSize('attachment_size')
                ->rules('mimes:pdf', 'max:1')
                ->prunable()
                ->deletable(false),

            // PHP answers 500 to a create that sends it: File::getStoringRules turns `file` into `sometimes|file`
            // inside the list of rules, which Laravel reads as one rule of that name (`php-bug-file-rule-on-create`).
            File::make('appendix')->rules('file'),

            field('attachment_name')->readonly(),

            field('attachment_size')->readonly(),

            Image::make('cover')
                ->path('covers')
                ->storeAs('cover')
                ->rules('image', 'max:1')
                ->prunable(),

            File::make('source'),
        ];
    }
}
