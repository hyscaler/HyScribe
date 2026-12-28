# SPDX-License-Identifier: AGPL-3.0-or-later
#
# What reference/shop-admin/golden.sh keeps of an answer: an Ajax body or the
# fields of an attachment's parent, an error page's message, or the head's
# end and the tags of the styles, scripts and marks looked for, in order.
use strict;
use warnings;
my ( $path, $file ) = @ARGV;
open my $in, '<', $file or die;
my $body = do { local $/; <$in> };
if ( $path =~ /action=get-attachment/ ) {
  print "$1\n" while $body =~ /("uploadedTo\w*":(?:"(?:[^"\\]|\\.)*"|[^,}]*))/g;
} elsif ( $path =~ /^admin-ajax/ ) {
  print $body;
} elsif ( $body =~ /<div class="wp-die-message">(.*?)<\/div>/s ) {
  print $1;
} else {
  while ( $body =~ /<(\/head|(?:link|script|p)\s[^>]*)>/g ) {
    my $tag = $1;
    if ( $tag eq '/head' ) { print "/head\n"; next }
    next unless $tag =~ /(?:class|id)=["'](?:ext-|tmpl-media-modal"|media-editor-js")/;
    my @kept;
    for my $name (qw(id class media title)) {
      push @kept, "$name=" . ( $1 // $2 ) if $tag =~ / $name=(?:"([^"]*)"|'([^']*)')/;
    }
    push @kept, "ver=$1" if $tag =~ /[?;]ver=(p\d+)/;
    my $line = join ' ', @kept;
    $line =~ s/ver=p[1-9]\d*/ver=pNEW/ if $path =~ /^post-new/;
    print "$line\n";
  }
}
