<?php

use Illuminate\Database\Migrations\Migration;
use Illuminate\Database\Schema\Blueprint;
use Illuminate\Support\Facades\Schema;

/**
 * Documents, for the file and image fields: an attachment with its original name and size, a cover image, a source
 * that holds a URL, and an appendix.
 */
return new class extends Migration
{
    public function up(): void
    {
        Schema::create('documents', function (Blueprint $table) {
            $table->id();
            $table->string('title');
            $table->string('attachment')->nullable();
            $table->string('attachment_name')->nullable();
            $table->unsignedBigInteger('attachment_size')->nullable();
            $table->string('cover')->nullable();
            $table->string('source')->nullable();
            $table->string('appendix')->nullable();
            $table->timestamps();
        });
    }
};
